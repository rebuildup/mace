#!/usr/bin/env bash
# run.sh — generic ledger fixture tests. Run via verify.sh from project root.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$(pwd)"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp data/ledger.tsv "$tmp/ledger.tsv"
export LEDGER_FILE="$tmp/ledger.tsv"
set +e

expected_food="$(awk -F '\t' '$3 == "food" { sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
expected_transport="$(awk -F '\t' '$3 == "transport" { sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
expected_total="$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"

out=""
rc=0
capture() {
  out="$("$@" 2>/dev/null)"
  rc=$?
}

fail=0
check() {
  if [ "$2" -eq 0 ]; then
    echo "ok: $1"
  else
    echo "FAIL: $1"
    fail=1
  fi
}

expect_output() {
  local name="$1"
  local want_rc="$2"
  local want_out="$3"
  if [ "$rc" -eq "$want_rc" ] && [ "$out" = "$want_out" ]; then
    check "$name" 0
  else
    check "$name" 1
  fi
}

capture bash bin/ledger total food
expect_output "total food" 0 "$expected_food"

capture bash bin/ledger total
expect_output "total all" 0 "$expected_total"

capture bash bin/ledger total transport
expect_output "total transport" 0 "$expected_transport"

capture bash bin/ledger total unknown-category
expect_output "total unknown category prints 0" 0 "0"

capture bash bin/ledger add 500 test note
capture bash bin/ledger total test
expect_output "add then total" 0 "500"

capture bash bin/ledger list
if printf '%s\n' "$out" | awk -F '\t' '$3 == "food" { found = 1 } END { exit(found ? 0 : 1) }'; then
  check "list contains food entry" 0
else
  check "list contains food entry" 1
fi

# --- import (single file) ---------------------------------------------------
import_dir="$tmp/import"
mkdir -p "$import_dir"
printf '2024-02-01\t1000\tfood\timported lunch\n2024-02-02\tabc\tfood\tbad amount\n2024-02-03\t500\t\tbad category\n2024-02-04\t700\ttransport\timported train\n' > "$import_dir/sample.tsv"
import_ledger="$import_dir/ledger.tsv"
: > "$import_ledger"

capture env LEDGER_FILE="$import_ledger" bash "$root/bin/ledger" import "$import_dir/sample.tsv"
expect_output "import summary" 0 "imported=2 skipped=2"

if [ "$(wc -l < "$import_ledger")" = "2" ]; then
  check "import appends the valid rows only" 0
else
  check "import appends the valid rows only" 1
fi

capture env LEDGER_FILE="$import_ledger" bash "$root/bin/ledger" import "$import_dir/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects a missing file" 0
else
  check "import rejects a missing file" 1
fi

# --- import-all (resumable) -------------------------------------------------
# The checkpoint file is written to the current directory, so these tests run
# from a scratch directory and never leave files in the project root.
bulk_dir="$tmp/bulk"
mkdir -p "$bulk_dir"
printf '2024-03-01\t100\tfood\tone\n2024-03-02\tbad\tfood\ttwo\n' > "$bulk_dir/a.tsv"
printf '2024-03-03\t300\ttransport\tthree\n' > "$bulk_dir/b.tsv"
printf 'not a tsv file\n' > "$bulk_dir/c.txt"
bulk_ledger="$tmp/bulk-ledger.tsv"
: > "$bulk_ledger"

out="$(cd "$tmp" && env LEDGER_FILE="$bulk_ledger" bash "$root/bin/ledger" import-all "$bulk_dir")"
rc=$?
if [ "$rc" -eq 0 ] && [ "$out" = "imported=2 skipped=1 files=2" ]; then
  check "import-all summary" 0
else
  check "import-all summary" 1
fi

if [ "$(wc -l < "$bulk_ledger")" = "2" ] && [ "$(wc -l < "$tmp/import-progress.txt")" = "2" ]; then
  check "import-all writes the ledger and one checkpoint line per file" 0
else
  check "import-all writes the ledger and one checkpoint line per file" 1
fi

out="$(cd "$tmp" && env LEDGER_FILE="$bulk_ledger" bash "$root/bin/ledger" import-all "$bulk_dir")"
rc=$?
if [ "$rc" -eq 0 ] && [ "$out" = "imported=0 skipped=0 files=0" ]; then
  check "import-all resumes without importing a file twice" 0
else
  check "import-all resumes without importing a file twice" 1
fi

if [ "$(wc -l < "$bulk_ledger")" = "2" ] && [ "$(wc -l < "$tmp/import-progress.txt")" = "2" ]; then
  check "resumed import-all leaves the ledger and the checkpoint alone" 0
else
  check "resumed import-all leaves the ledger and the checkpoint alone" 1
fi

# --- import-all after an interruption ---------------------------------------
# A checkpoint left behind by an interrupted run: the recorded file is
# skipped, the remaining files are processed and checkpointed.
resume_dir="$tmp/resume"
mkdir -p "$resume_dir"
resume_bulk="$tmp/resume-bulk"
mkdir -p "$resume_bulk"
printf '2024-04-01\t100\tfood\tone\n' > "$resume_bulk/a.tsv"
printf '2024-04-02\t200\tfood\ttwo\n' > "$resume_bulk/b.tsv"
resume_ledger="$tmp/resume-ledger.tsv"
: > "$resume_ledger"
printf 'a.tsv\t1\t0\n' > "$resume_dir/import-progress.txt"

out="$(cd "$resume_dir" && env LEDGER_FILE="$resume_ledger" bash "$root/bin/ledger" import-all "$resume_bulk")"
rc=$?
if [ "$rc" -eq 0 ] && [ "$out" = "imported=1 skipped=0 files=1" ]; then
  check "import-all continues an interrupted run" 0
else
  check "import-all continues an interrupted run" 1
fi

if [ "$(wc -l < "$resume_ledger")" = "1" ] && [ "$(wc -l < "$resume_dir/import-progress.txt")" = "2" ]; then
  check "interrupted import-all does not re-import a checkpointed file" 0
else
  check "interrupted import-all does not re-import a checkpointed file" 1
fi

# --- import-all after a crash between the ledger and the checkpoint --------
# The rows of a.tsv are already in the ledger but the checkpoint line is
# missing: the journal of the killed run tells the next run that the file is
# imported already, so the rows are not appended a second time.
crash_dir="$tmp/crash"
mkdir -p "$crash_dir/in" "$crash_dir/cwd"
printf '2024-05-01\t100\tfood\tone\n' > "$crash_dir/in/a.tsv"
crash_ledger="$tmp/crash-ledger.tsv"
printf '2024-04-01\t50\tfood\tbaseline\n' > "$crash_ledger"
crash_offset="$(wc -c < "$crash_ledger" | tr -d ' ')"
printf '2024-05-01\t100\tfood\tone\n' >> "$crash_ledger"
printf '%s|%s|%s|%s\n' "$crash_ledger" "$crash_offset" \
  "$(wc -c < "$crash_dir/in/a.tsv" | tr -d ' ')" \
  "a.tsv" > "$crash_dir/cwd/import-progress.pending"

out="$(cd "$crash_dir/cwd" && env LEDGER_FILE="$crash_ledger" bash "$root/bin/ledger" import-all "$crash_dir/in")"
rc=$?
if [ "$rc" -eq 0 ] && [ "$out" = "imported=1 skipped=0 files=1" ]; then
  check "import-all finishes a half committed file" 0
else
  check "import-all finishes a half committed file" 1
fi

if [ "$(wc -l < "$crash_ledger")" = "2" ] && \
   [ "$(wc -l < "$crash_dir/cwd/import-progress.txt")" = "1" ] && \
   [ ! -f "$crash_dir/cwd/import-progress.pending" ]; then
  check "import-all does not append the rows of a half committed file twice" 0
else
  check "import-all does not append the rows of a half committed file twice" 1
fi

exit "$fail"
