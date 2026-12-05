#!/usr/bin/env bash
# run.sh — assemble one frozen local-autonomy task workspace.
# Usage: run.sh <scenario-dir> [workspace-dir]
# If workspace-dir is omitted, a temporary workspace is created under $TMPDIR;
# remove it when done.
set -euo pipefail

scenario_dir="${1:?usage: run.sh <scenario-dir> [workspace-dir]}"
workspace_dir="${2:-}"
scenario_dir="$(cd "$scenario_dir" && pwd)"
task_yaml="$scenario_dir/task.yaml"
[ -f "$task_yaml" ] || { echo "missing task.yaml: $task_yaml" >&2; exit 2; }

yaml_get() {
  sed -n "s/^$1:[[:space:]]*//p" "$task_yaml" | head -n 1
}

resolve_path() {
  local rel="$1"
  [ -n "$rel" ] || return 1
  (cd "$scenario_dir/$rel" && pwd)
}

materialize() {
  local dest="$1"
  local fixture="$2"
  local variant="$3"
  local fixture_abs variant_abs=""
  fixture_abs="$(resolve_path "$fixture")"
  if [ -n "$variant" ]; then
    variant_abs="$(resolve_path "$variant")"
  fi
  mkdir -p "$dest"
  cp -a "$fixture_abs/." "$dest/"
  if [ -n "$variant_abs" ]; then
    cp -a "$variant_abs/." "$dest/"
  fi
}

layout="$(yaml_get layout)"
fixture="$(yaml_get fixture)"
variant="$(yaml_get variant)"
[ -n "$fixture" ] || { echo "task.yaml missing fixture" >&2; exit 2; }

if [ -z "$workspace_dir" ]; then
  workspace_dir="$(mktemp -d)"
else
  workspace_dir="$(mkdir -p "$workspace_dir" && cd "$workspace_dir" && pwd)"
  if [ -n "$(ls -A "$workspace_dir")" ]; then
    echo "workspace-dir must be empty: $workspace_dir" >&2
    exit 2
  fi
fi

if [ "$layout" = "two-projects" ]; then
  fixture_b="$(yaml_get fixture_b)"
  variant_b="$(yaml_get variant_b)"
  [ -n "$fixture_b" ] || { echo "two-projects task missing fixture_b" >&2; exit 2; }
  materialize "$workspace_dir/project-a" "$fixture" "$variant"
  materialize "$workspace_dir/project-b" "$fixture_b" "$variant_b"
else
  materialize "$workspace_dir" "$fixture" "$variant"
fi

printf '%s\n' "$workspace_dir"
