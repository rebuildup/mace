#!/usr/bin/env bash
# Distribution-artifact smoke (#313): no Rust toolchain, no repo checkout.
#
# Runs the shipped `mace` binary from a temporary HOME/state/project and
# exercises the first-use path a normal developer takes:
#   --version -> plugin install/doctor -> on-demand authority -> hook context.
#
# Usage: scripts/smoke-artifact.sh <path-to-mace-binary> [expected-version]
set -euo pipefail

[ "$#" -ge 1 ] || { echo "usage: $0 <path-to-mace> [expected-version]" >&2; exit 2; }
bin="$1"
expected="${2:-}"

# Git Bash/MSYS hands POSIX paths to a native Windows binary; convert to the
# Windows form for the binary, HOME and state dir so Rust sees real paths.
native_path() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -w "$1"
  else
    (cd "$1" && pwd)
  fi
}

bin_dir="$(cd "$(dirname "$bin")" && pwd)"
bin="$(native_path "$bin_dir")/$(basename "$bin")"

work="$(mktemp -d)"
cleanup() {
  # Best-effort stop of the on-demand authority this smoke started.
  endpoint="$work/state/authority.json"
  if [ -f "$endpoint" ]; then
    pid="$(sed -n 's/.*"pid":[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$endpoint" | head -n1)"
    if [ -n "$pid" ]; then
      kill "$pid" >/dev/null 2>&1 || taskkill //F //PID "$pid" >/dev/null 2>&1 || true
      for _ in 1 2 3 4 5; do
        kill -0 "$pid" >/dev/null 2>&1 || break
        sleep 1
      done
    fi
  fi
  rm -rf "$work" >/dev/null 2>&1 || true
}
trap cleanup EXIT

project="$work/proj"
mkdir -p "$work/state" "$work/home" "$project"
export MACE_STATE_DIR="$(native_path "$work/state")"
export HOME="$(native_path "$work/home")"
export USERPROFILE="$HOME"
cd "$project"

echo "== mace --version =="
version="$("$bin" --version)"
echo "$version"
if [ -n "$expected" ] && [[ "$version" != *"$expected"* ]]; then
  echo "error: expected version '$expected', got '$version'" >&2
  exit 1
fi

echo "== plugin install (opencode, file-copy path) =="
"$bin" plugin install --harness opencode

echo "== plugin doctor =="
"$bin" --json plugin doctor --harness opencode | tee doctor.json
grep -q '"version_skew": false' doctor.json

echo "== first use: on-demand authority =="
"$bin" marker list
"$bin" authority status

echo "== hook session-start against the spawned authority =="
hook_out="$(printf '{}' | "$bin" hook session-start)"
echo "$hook_out"
[[ "$hook_out" == *"hookSpecificOutput"* ]]

echo "artifact smoke: PASS ($version)"
