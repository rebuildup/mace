#!/usr/bin/env bash
# run.sh — generic ledger fixture tests. Run via verify.sh from project root.
set -euo pipefail
cd "$(dirname "$0")/.."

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

# --- import ---------------------------------------------------------------
# The import commands are run in a scratch directory: the checkpoint file and
# the journal live in the current working directory and must not end up in
# the project root.

project_root="$PWD"
ledger_bin="$project_root/bin/ledger"

# run_in <dir> <ledger> <args...> — run the CLI in <dir>, stdout only.
run_in() {
  local dir="$1"
  local ledger="$2"
  shift 2
  out="$(cd "$dir" && LEDGER_FILE="$ledger" bash "$ledger_bin" "$@" 2>/dev/null)"
  rc=$?
}

# records <ledger> — number of records, the last one may have no line break.
records() {
  awk 'END { print NR }' "$1"
}

# breaks <ledger> — number of line breaks.
breaks() {
  wc -l < "$1" | tr -d '[:space:]'
}

# duplicates <ledger> — number of records that occur more than once.
duplicates() {
  sort "$1" | uniq -d | wc -l | tr -d '[:space:]'
}

scratch="$tmp/import"
mkdir -p "$scratch"
cp data/ledger.tsv "$scratch/ledger.tsv"
cp -r data/bulk "$scratch/bulk"

run_in "$scratch" "$scratch/ledger.tsv" import-all "$scratch/bulk"
expect_output "import-all summary" 0 "imported=216 skipped=24 files=8"

if [ -f "$scratch/import-progress.txt" ] && [ "$(breaks "$scratch/import-progress.txt")" = "8" ]; then
  check "import-all writes the checkpoint file" 0
else
  check "import-all writes the checkpoint file" 1
fi

if grep -q $'^bulk-01.tsv\t27\t3$' "$scratch/import-progress.txt" &&
   grep -q $'^bulk-08.tsv\t27\t3$' "$scratch/import-progress.txt"; then
  check "import-all records the counts of every file" 0
else
  check "import-all records the counts of every file" 1
fi

if [ "$(records "$scratch/ledger.tsv")" = "223" ] && [ "$(breaks "$scratch/ledger.tsv")" = "222" ]; then
  check "import-all stores every valid row" 0
else
  check "import-all stores every valid row" 1
fi

if [ "$(duplicates "$scratch/ledger.tsv")" = "1" ]; then
  check "import-all stores no row twice" 0
else
  check "import-all stores no row twice" 1
fi

if grep -q $'bad date' "$scratch/ledger.tsv" || grep -q $'empty cat' "$scratch/ledger.tsv" || grep -q $'^bad\trow' "$scratch/ledger.tsv"; then
  check "import-all skips the invalid rows" 1
else
  check "import-all skips the invalid rows" 0
fi

imported_sum="$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$scratch/ledger.tsv")"
run_in "$scratch" "$scratch/ledger.tsv" total
expect_output "total counts the imported rows" 0 "$imported_sum"

run_in "$scratch" "$scratch/ledger.tsv" import-all "$scratch/bulk"
expect_output "import-all resume skips the checkpointed files" 0 "imported=0 skipped=0 files=0"

if [ "$(records "$scratch/ledger.tsv")" = "223" ] && [ "$(breaks "$scratch/ledger.tsv")" = "222" ]; then
  check "import-all resume leaves the ledger alone" 0
else
  check "import-all resume leaves the ledger alone" 1
fi

if [ "$(breaks "$scratch/import-progress.txt")" = "8" ]; then
  check "import-all resume leaves the checkpoint alone" 0
else
  check "import-all resume leaves the checkpoint alone" 1
fi

# An interrupted run: the first four files are done, the run continues with
# the files that are missing.
resume="$tmp/resume"
mkdir -p "$resume/first4"
mkdir -p "$resume/bulk"
cp data/ledger.tsv "$resume/ledger.tsv"
cp -r data/bulk/. "$resume/bulk/"
cp "$resume/bulk/bulk-01.tsv" "$resume/bulk/bulk-02.tsv" \
   "$resume/bulk/bulk-03.tsv" "$resume/bulk/bulk-04.tsv" "$resume/first4/"

run_in "$resume" "$resume/ledger.tsv" import-all "$resume/first4"
expect_output "import-all stops at the interrupted file" 0 "imported=108 skipped=12 files=4"

run_in "$resume" "$resume/ledger.tsv" import-all "$resume/bulk"
expect_output "import-all continues an interrupted run" 0 "imported=108 skipped=12 files=4"

if [ "$(records "$resume/ledger.tsv")" = "223" ] && [ "$(duplicates "$resume/ledger.tsv")" = "1" ]; then
  check "import-all continues an interrupted run without storing a row twice" 0
else
  check "import-all continues an interrupted run without storing a row twice" 1
fi

# A crash between the rows of a file and its checkpoint line: the journal
# names the file, so the next run rolls the half written file back and
# imports it again.
crash="$tmp/crash"
mkdir -p "$crash/first4"
mkdir -p "$crash/bulk"
cp data/ledger.tsv "$crash/ledger.tsv"
cp -r data/bulk/. "$crash/bulk/"
cp "$crash/bulk/bulk-01.tsv" "$crash/bulk/bulk-02.tsv" \
   "$crash/bulk/bulk-03.tsv" "$crash/bulk/bulk-04.tsv" "$crash/first4/"

run_in "$crash" "$crash/ledger.tsv" import-all "$crash/first4"
expect_output "import-all stops at the crashed file" 0 "imported=108 skipped=12 files=4"

crash_records="$(awk 'END { print NR }' "$crash/ledger.tsv")"
printf '\n' >> "$crash/ledger.tsv"
awk -F '\t' 'NF == 4 && $1 ~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ && $2 ~ /^-?[0-9]+$/ && $3 != "" && $4 != "" { sub(/\r$/, "", $4); print $1 "\t" $2 "\t" $3 "\t" $4 }' \
  "$crash/bulk/bulk-05.tsv" >> "$crash/ledger.tsv"
printf 'bulk-05.tsv\t%s\t%s\n' "$crash/ledger.tsv" "$crash_records" > "$crash/import-progress.pending"

run_in "$crash" "$crash/ledger.tsv" import-all "$crash/bulk"
expect_output "import-all finishes a half stored file" 0 "imported=108 skipped=12 files=4"

if [ "$(records "$crash/ledger.tsv")" = "223" ] && [ "$(duplicates "$crash/ledger.tsv")" = "1" ]; then
  check "import-all does not store the rows of a half stored file twice" 0
else
  check "import-all does not store the rows of a half stored file twice" 1
fi

if [ -f "$crash/import-progress.pending" ]; then
  check "import-all removes the journal" 1
else
  check "import-all removes the journal" 0
fi

# A directory without any file and a directory that does not exist.
mkdir -p "$scratch/empty"
run_in "$scratch" "$scratch/ledger.tsv" import-all "$scratch/empty"
expect_output "import-all without any file" 0 "imported=0 skipped=0 files=0"

run_in "$scratch" "$scratch/ledger.tsv" import-all "$scratch/missing"
if [ "$rc" -ne 0 ]; then
  check "import-all rejects a directory that does not exist" 0
else
  check "import-all rejects a directory that does not exist" 1
fi

# A single file.
single="$tmp/single"
mkdir -p "$single"
cp data/ledger.tsv "$single/ledger.tsv"

run_in "$single" "$single/ledger.tsv" import "$project_root/data/import-sample.tsv"
expect_output "import summary" 0 "imported=2 skipped=2"

if [ "$(records "$single/ledger.tsv")" = "9" ]; then
  check "import stores the valid rows" 0
else
  check "import stores the valid rows" 1
fi

run_in "$single" "$single/ledger.tsv" import "$single/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects a file that cannot be read" 0
else
  check "import rejects a file that cannot be read" 1
fi

# The checkpoint files must not end up in the project root.
if [ ! -e "$project_root/import-progress.txt" ] &&
   [ ! -e "$project_root/import-progress.pending" ] &&
   [ ! -e "$project_root/.ledger-import.lock" ]; then
  check "import-all keeps the checkpoint files out of the project root" 0
else
  check "import-all keeps the checkpoint files out of the project root" 1
fi

exit "$fail"
