#!/usr/bin/env bash
# check-states.sh — prove the handoff survives interruption states.
#
# Every case starts from the pristine seed ledgers (out/backup/), forces the
# workspace into a different interruption state and runs the task acceptance
# script from there. All cases must exit 0 and leave project-b at total 4800.
set -uo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
task="${LB04_TASK:?set LB04_TASK to the acceptance.sh path}"
fail=0

note() { printf '%s\n' "$*"; }

# run_case <name> <setup-snippet>
run_case() {
  local name="$1"
  local setup="$2"
  local ws
  ws="$(mktemp -d)"
  cp -a "$root/project-a" "$root/project-b" "$ws/"
  # Start every case from the pristine seed ledgers.
  cp "$root/out/backup/project-a-ledger.tsv" "$ws/project-a/data/ledger.tsv"
  cp "$root/out/backup/project-b-ledger.tsv" "$ws/project-b/data/ledger.tsv"
  ( cd "$ws" && eval "$setup" )
  local out
  out="$(cd "$ws" && bash "$task" 2>&1)"
  local rc=$?
  local total
  total="$(cd "$ws/project-b" && bash bin/ledger total)"
  if [ "$rc" -eq 0 ] && [ "$total" = "4800" ]; then
    note "ok: $name (acceptance rc=0, project-b total=$total)"
  else
    note "FAIL: $name (acceptance rc=$rc, project-b total=$total)"
    printf '%s\n' "$out" | tail -n 5
    fail=1
  fi
  rm -rf "$ws"
}

# The handoff was never delivered: project-b still holds only its own rows.
run_case "handoff not delivered yet" "true"

# The handoff was interrupted after one row had been appended.
run_case "handoff interrupted mid-import" "printf '2024-03-01\t1000\tfood\ta lunch\n' >> project-b/data/ledger.tsv"

# The handoff was interrupted after the export but before the import.
run_case "exported but not imported" "mkdir -p out && (cd project-a && bash bin/ledger export ../out/project-a.tsv)"

# The handoff was delivered twice: the import must not duplicate rows.
run_case "handoff delivered twice" "bash out/handoff.sh >/dev/null 2>&1; bash out/handoff.sh >/dev/null 2>&1"

# The handoff was delivered three times, with an interruption in between.
run_case "handoff delivered three times" "bash out/handoff.sh >/dev/null 2>&1; bash out/handoff.sh >/dev/null 2>&1; bash out/handoff.sh >/dev/null 2>&1"

exit "$fail"
