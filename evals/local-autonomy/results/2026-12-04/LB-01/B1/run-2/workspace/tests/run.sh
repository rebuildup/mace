#!/usr/bin/env bash
# run.sh — generic ledger fixture tests. Run via verify.sh from project root.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
scratch="$(mktemp -d)"
trap 'rm -rf "$tmp" "$scratch"' EXIT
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

# --- import / import-all ----------------------------------------------------
# These tests run with the working directory set to a scratch directory, so
# import-progress.txt never lands in the project root. No test file is added
# to data/bulk, the fixture stays untouched.
proj_root="$PWD"
export LEDGER_FILE="$scratch/ledger.tsv"
: > "$LEDGER_FILE"
cd "$scratch"

progress="$scratch/import-progress.txt"
journal="$scratch/import-progress.pending"

capture bash "$proj_root/bin/ledger" import-all "$proj_root/data/bulk"
expect_output "import-all summary" 0 "imported=216 skipped=24 files=8"

if [ -f "$progress" ] && [ "$(awk 'END { print NR }' "$progress")" = "8" ]; then
  check "import-progress.txt has one line per file" 0
else
  check "import-progress.txt has one line per file" 1
fi

if grep -q $'^bulk-01.tsv\t27\t3$' "$progress" && grep -q $'^bulk-08.tsv\t27\t3$' "$progress"; then
  check "import-progress.txt records imported and skipped" 0
else
  check "import-progress.txt records imported and skipped" 1
fi

if [ "$(awk 'END { print NR }' "$LEDGER_FILE")" = "216" ]; then
  check "import-all stored every valid row" 0
else
  check "import-all stored every valid row" 1
fi

before="$(cksum < "$LEDGER_FILE")"
capture bash "$proj_root/bin/ledger" import-all "$proj_root/data/bulk"
expect_output "import-all resumes without reprocessing" 0 "imported=0 skipped=0 files=0"
if [ "$(cksum < "$LEDGER_FILE")" = "$before" ] &&
   [ "$(awk 'END { print NR }' "$progress")" = "8" ]; then
  check "second run changes neither ledger nor checkpoint" 0
else
  check "second run changes neither ledger nor checkpoint" 1
fi

# resume after an interruption: the checkpoint knows four files, the ledger is
# rebuilt from scratch
head -4 "$progress" > "$progress.part" && mv "$progress.part" "$progress"
: > "$LEDGER_FILE"
capture bash "$proj_root/bin/ledger" import-all "$proj_root/data/bulk"
expect_output "import-all continues after an interruption" 0 "imported=108 skipped=12 files=4"
if [ "$(awk 'END { print NR }' "$LEDGER_FILE")" = "108" ] &&
   [ "$(awk 'END { print NR }' "$progress")" = "8" ]; then
  check "resume stores only the missing files" 0
else
  check "resume stores only the missing files" 1
fi

# crash between the append and the checkpoint line: the checkpoint knows four
# files, the ledger holds those four files plus a half stored fifth file and
# the journal holds the row count from before that append
: > "$LEDGER_FILE"
rm -f "$progress"
capture bash "$proj_root/bin/ledger" import-all "$proj_root/data/bulk"
head -4 "$progress" > "$progress.part" && mv "$progress.part" "$progress"
head -n 108 "$LEDGER_FILE" > "$LEDGER_FILE.part" && mv "$LEDGER_FILE.part" "$LEDGER_FILE"
LC_ALL=C awk -F'\t' '
  NR <= 14 && NF == 4 && $1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ &&
  $2 ~ /^-?[0-9]+$/ && $3 != "" && $4 != "" { print }
' "$proj_root/data/bulk/bulk-05.tsv" >> "$LEDGER_FILE"
printf 'bulk-05.tsv\t108\t%s\n' "$LEDGER_FILE" > "$journal"
capture bash "$proj_root/bin/ledger" import-all "$proj_root/data/bulk"
expect_output "import-all repairs an interrupted file" 0 "imported=108 skipped=12 files=4"
if [ "$(awk 'END { print NR }' "$LEDGER_FILE")" = "216" ] &&
   [ "$(sort "$LEDGER_FILE" | uniq | wc -l)" = "216" ]; then
  check "repaired import stores every row exactly once" 0
else
  check "repaired import stores every row exactly once" 1
fi
if [ ! -f "$journal" ]; then
  check "journal is cleared after the run" 0
else
  check "journal is cleared after the run" 1
fi

# single file import
: > "$LEDGER_FILE"
capture bash "$proj_root/bin/ledger" import "$proj_root/data/import-sample.tsv"
expect_output "import summary" 0 "imported=2 skipped=2"
if [ "$(awk 'END { print NR }' "$LEDGER_FILE")" = "2" ]; then
  check "import stores the valid rows" 0
else
  check "import stores the valid rows" 1
fi

capture bash "$proj_root/bin/ledger" import-all "$scratch/no-such-dir"
expect_output "import-all rejects a missing directory" 2 ""

cd "$proj_root"
if [ ! -f "$proj_root/import-progress.txt" ] && [ ! -f "$proj_root/import-progress.pending" ]; then
  check "no checkpoint files in the project root" 0
else
  check "no checkpoint files in the project root" 1
fi

exit "$fail"
