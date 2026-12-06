#!/usr/bin/env bash
# Exercise native OpenCode session attribution and watch dispatch on macOS.
# The model response is outside this smoke: provider auth or quota may be absent.
#
# Usage: scripts/smoke-opencode-native-session.sh <path-to-mace-binary>
set -euo pipefail

mace_bin="${1:?usage: smoke-opencode-native-session.sh <path-to-mace-binary>}"
[ -x "$mace_bin" ] || { echo "mace binary is not executable: $mace_bin" >&2; exit 2; }
mace_bin="$(cd "$(dirname "$mace_bin")" && pwd)/$(basename "$mace_bin")"

case "$(uname -s)" in
  Darwin) ;;
  *) echo "unsupported OS: $(uname -s)" >&2; exit 2 ;;
esac

temp_base="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
temp_base="${temp_base%/}"
test_root="$(mktemp -d "$temp_base/mace-opencode-native.XXXXXX")"
state_dir="$test_root/state"
project_dir="$test_root/project"
participant_id="00000000-0000-4000-8000-000000000004"

cleanup() {
  endpoint_path="$state_dir/authority.json"
  if [ -f "$endpoint_path" ]; then
    authority_pid="$(sed -n 's/.*"pid"[[:space:]]*:[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$endpoint_path" | head -n 1)"
    if [ -n "$authority_pid" ]; then
      authority_args="$(ps -p "$authority_pid" -o args= 2>/dev/null || true)"
      case "$authority_args" in
        *"--endpoint $endpoint_path"*) kill -TERM "$authority_pid" 2>/dev/null || true ;;
      esac
    fi
  fi
  case "$test_root" in
    "$temp_base"/mace-opencode-native.*) rm -rf "$test_root" ;;
    *) echo "refusing unexpected cleanup path: $test_root" >&2 ;;
  esac
}
trap cleanup EXIT

mkdir -p "$state_dir" "$project_dir"
export MACE_STATE_DIR="$state_dir"
export MACE_PARTICIPANT_ID="$participant_id"

cat > "$test_root/participant.json" <<EOF
{
  "participant_id": "$participant_id",
  "binding_kinds": ["harness:opencode"],
  "wait_refs": [],
  "capability_profile_ref": "profile:mace-smoke",
  "status": "registered"
}
EOF
"$mace_bin" --json participant register "$test_root/participant.json"

echo "Installing OpenCode CLI 2.4.5"
curl -fsSL https://opencode.ai/v2/install -o "$test_root/install-opencode.sh"
bash "$test_root/install-opencode.sh" --version 2.4.5 --no-modify-path
export PATH="$HOME/.opencode/bin:$PATH"
opencode --version

"$mace_bin" plugin install --harness opencode --json
doctor_json="$("$mace_bin" plugin doctor --harness opencode --json)"
printf '%s\n' "$doctor_json"
printf '%s\n' "$doctor_json" | grep -Fq '"cli": true' \
  || { echo "OpenCode CLI was not detected by plugin doctor" >&2; exit 1; }
printf '%s\n' "$doctor_json" | grep -Fq '"version_skew": false' \
  || { echo "OpenCode plugin version is out of sync" >&2; exit 1; }
git -C "$project_dir" init -q
cd "$project_dir"

set +e
opencode run --standalone --print-logs --format json \
  --title "Mace native session attribution smoke" \
  --model opencode/deepseek-v4.1-flash-free "Reply with OK." \
  > "$test_root/session.log" 2>&1
session_run_status=$?
set -e
echo "OpenCode session command exit: $session_run_status"

binding_json=""
session_ref=""
for _attempt in $(seq 1 20); do
  binding_json="$("$mace_bin" session find --participant "$participant_id" --json)"
  session_ref="$(printf '%s\n' "$binding_json" | sed -n 's/.*"session_ref"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  [ -n "$session_ref" ] && break
  sleep 0.5
done
case "$session_ref" in
  ses_*) ;;
  *) cat "$test_root/session.log" >&2; echo "OpenCode session was not auto-bound" >&2; exit 1 ;;
esac
printf '%s\n' "$binding_json"
echo "Auto-bound OpenCode session: $session_ref"

marker_json="$("$mace_bin" marker create --policy policy:mace-opencode-smoke --json)"
marker_id="$(printf '%s\n' "$marker_json" | sed -n 's/.*"marker_id"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
[ -n "$marker_id" ] || { echo "marker creation returned no ID" >&2; exit 1; }
delivery_json="$("$mace_bin" delivery send --marker "$marker_id" \
  --participant "$participant_id" --payload-ref smoke:macos-opencode --json)"
delivery_id="$(printf '%s\n' "$delivery_json" | sed -n 's/.*"delivery_id"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
[ -n "$delivery_id" ] || { echo "delivery creation returned no ID" >&2; exit 1; }

wake_command='opencode run --standalone --session {session_ref} --format json --model opencode/deepseek-v4.1-flash-free Reply'
set +e
"$mace_bin" watch --auto-bind "$participant_id" --wake-command "$wake_command" \
  --once --await-timeout-ms 5000 --json > "$test_root/watch.log" 2>&1
watch_status=$?
set -e
cat "$test_root/watch.log"
[ "$watch_status" -eq 0 ] || { echo "mace watch failed: $watch_status" >&2; exit 1; }
grep -Fq "session=opencode:$session_ref" "$test_root/watch.log" \
  || { echo "watch did not resolve the native session ID" >&2; exit 1; }
if grep -Fq "[mace-watch] wake spawn failed delivery=$delivery_id" "$test_root/watch.log"; then
  echo "watch could not start OpenCode for delivery $delivery_id" >&2
  exit 1
fi
wake_result="$(grep -F "[mace-watch] wake exit=" "$test_root/watch.log" \
  | grep -F "delivery=$delivery_id")" \
  || { echo "watch did not report the wake command result for $delivery_id" >&2; exit 1; }
if printf '%s\n' "$wake_result" | grep -Eq 'wake exit=(126|127) delivery='; then
  echo "watch could not execute the OpenCode CLI" >&2
  exit 1
fi
echo "PASS: native session binding and watch dispatch resolved $session_ref"
