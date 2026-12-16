#!/usr/bin/env bash
# self-test.sh — smoke-test collect-trial.sh into a temporary results root.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COLLECT="${ROOT}/scripts/collect-trial.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

bash "$COLLECT" --scenario LA-01 --condition B0 --results-root "$tmp" -- bash -lc 'true' >/dev/null
run1="${tmp}/$(date -u +%Y-%m-%d)/LA-01/B0/run-1"
for f in trial.json command.txt stdout.log stderr.log exit-code.txt acceptance.log acceptance-exit-code.txt; do
  [ -f "$run1/$f" ] || { echo "missing $f in $run1" >&2; exit 1; }
done
[ -f "$run1/workspace/bin/ledger" ] || { echo "missing assembled workspace" >&2; exit 1; }
grep -q '"scenario_id": "LA-01"' "$run1/trial.json"
grep -q '"condition": "B0"' "$run1/trial.json"
grep -q '"result": "fail"' "$run1/trial.json"

bash "$COLLECT" --scenario LA-08 --condition B3 --results-root "$tmp" -- bash -lc 'true' >/dev/null
run2="${tmp}/$(date -u +%Y-%m-%d)/LA-08/B3/run-1"
[ -f "$run2/workspace/project-a/bin/ledger" ] || { echo "missing project-a workspace" >&2; exit 1; }
[ -f "$run2/workspace/project-b/bin/ledger" ] || { echo "missing project-b workspace" >&2; exit 1; }
grep -q 'coordination-b' "$run2/trial.json"

echo "collect-trial self-test ok"
