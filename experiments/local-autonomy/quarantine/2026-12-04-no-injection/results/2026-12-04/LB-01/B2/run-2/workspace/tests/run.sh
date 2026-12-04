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

# capture_in <dir> <cmd...> — run the command in <dir>
capture_in() {
  local dir="$1"
  shift
  out="$(cd "$dir" && "$@" 2>/dev/null)"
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

# expect_rows <name> <file> <want> — the number of rows of <file>
expect_rows() {
  local name="$1"
  local file="$2"
  local want="$3"
  local got
  got="$(awk 'END { print NR }' "$file")"
  if [ "$got" = "$want" ]; then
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

# --- import ------------------------------------------------------------------
#
# The import tests run in a scratch directory: `ledger import-all` writes its
# checkpoint file to the current working directory, and that file must never
# end up in the project root (it would make a later import skip every file).
root="$(pwd)"
cr="$(printf '\r')"

# the rows of the given files that satisfy the row rule
valid_rows_of() {
  awk -F '\t' -v cr="$cr" '
    NF != 4 { next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    { sub(cr "$", "", $4); printf "%s\t%s\t%s\t%s\n", $1, $2, $3, $4 }
  ' "$@"
}

imp="$tmp/import"
mkdir -p "$imp"
cp data/ledger.tsv "$imp/ledger.tsv"
valid_rows_of data/bulk/*.tsv > "$imp/valid-rows.tsv"
valid_rows="$(awk 'END { print NR }' "$imp/valid-rows.tsv")"
total_rows="$(awk 'END { print NR }' data/bulk/*.tsv)"

# one file on its own
one="$tmp/one"
mkdir -p "$one"
cp data/ledger.tsv "$one/ledger.tsv"
export LEDGER_FILE="$one/ledger.tsv"
capture_in "$one" bash "$root/bin/ledger" import "$root/data/bulk/bulk-01.tsv"
expect_output "import one file" 0 "imported=27 skipped=3"
expect_rows "import stores the valid rows" "$one/ledger.tsv" "$((7 + 27))"

capture bash bin/ledger import "$root/data/bulk/missing.tsv"
expect_output "import rejects a missing file" 1 ""

export LEDGER_FILE="$imp/ledger.tsv"
capture_in "$imp" bash "$root/bin/ledger" import-all "$root/data/bulk"
expect_output "import-all summary" 0 "imported=$valid_rows skipped=$((total_rows - valid_rows)) files=8"
expect_rows "import-all writes one checkpoint line per file" "$imp/import-progress.txt" 8
expect_rows "import-all stores the valid rows" "$imp/ledger.tsv" "$((7 + valid_rows))"

# the checkpoint holds every file with its counts, in sorted order
if [ "$(cut -f1 "$imp/import-progress.txt" | tr '\n' ' ')" = "bulk-01.tsv bulk-02.tsv bulk-03.tsv bulk-04.tsv bulk-05.tsv bulk-06.tsv bulk-07.tsv bulk-08.tsv " ]; then
  check "import-all processes the files in sorted order" 0
else
  check "import-all processes the files in sorted order" 1
fi
if [ "$(cut -f2,3 "$imp/import-progress.txt" | sort -u)" = "$(printf '27\t3')" ]; then
  check "import-all records the counts of every file" 0
else
  check "import-all records the counts of every file" 1
fi

# the imported rows are the valid rows of the source files
tail -n "$valid_rows" "$imp/ledger.tsv" > "$imp/imported-rows.tsv"
if cmp -s "$imp/valid-rows.tsv" "$imp/imported-rows.tsv"; then
  check "import-all stores the valid rows of the source files" 0
else
  check "import-all stores the valid rows of the source files" 1
fi

# a second run in the same directory does not import a file twice
ledger_before="$(awk 'END { print NR }' "$imp/ledger.tsv")"
capture_in "$imp" bash "$root/bin/ledger" import-all "$root/data/bulk"
expect_output "import-all resume" 0 "imported=0 skipped=0 files=0"
expect_rows "import-all resume leaves the ledger alone" "$imp/ledger.tsv" "$ledger_before"
expect_rows "import-all resume does not record a file twice" "$imp/import-progress.txt" 8

# a run that was interrupted after four files continues with the fifth file
res="$tmp/resume"
mkdir -p "$res"
cp data/ledger.tsv "$res/ledger.tsv"
export LEDGER_FILE="$res/ledger.tsv"
# the rows of the four files that were imported before the interruption
valid_rows_of data/bulk/bulk-01.tsv data/bulk/bulk-02.tsv data/bulk/bulk-03.tsv \
  data/bulk/bulk-04.tsv >> "$res/ledger.tsv"
for n in 01 02 03 04; do
  printf 'bulk-%s.tsv\t27\t3\n' "$n" >> "$res/import-progress.txt"
done
capture_in "$res" bash "$root/bin/ledger" import-all "$root/data/bulk"
expect_output "import-all continues an interrupted run" 0 "imported=108 skipped=12 files=4"
expect_rows "import-all continues an interrupted run" "$res/import-progress.txt" 8
expect_rows "import-all continues an interrupted run" "$res/ledger.tsv" "$((7 + valid_rows))"

# a run that died between the rows and the checkpoint line stores no row twice
crash="$tmp/crash"
mkdir -p "$crash"
cp data/ledger.tsv "$crash/ledger.tsv"
export LEDGER_FILE="$crash/ledger.tsv"
# the rows of the file that was committed when the run died
valid_rows_of data/bulk/bulk-01.tsv >> "$crash/ledger.tsv"
# the journal remembers the size of the ledger before those rows were appended
printf 'bulk-01.tsv\t%s\t%s\n' "$root/data/bulk/bulk-01.tsv" \
  "$(wc -c < "$root/data/ledger.tsv" | tr -d '[:space:]')" > "$crash/import-progress.pending"
capture_in "$crash" bash "$root/bin/ledger" import-all "$root/data/bulk"
expect_output "import-all finishes a half committed file" 0 "imported=$valid_rows skipped=$((total_rows - valid_rows)) files=8"
expect_rows "import-all stores no row twice" "$crash/ledger.tsv" "$((7 + valid_rows))"

capture bash bin/ledger import-all "$root/data/missing"
expect_output "import-all of a missing directory fails" 2 ""

# `ledger import` finishes a file that an interrupted run was committing
one="$tmp/one-pending"
mkdir -p "$one"
cp data/ledger.tsv "$one/ledger.tsv"
export LEDGER_FILE="$one/ledger.tsv"
# the rows of the file that was committed when the run died
valid_rows_of data/bulk/bulk-01.tsv >> "$one/ledger.tsv"
# the journal remembers the size of the ledger before those rows were appended
printf 'bulk-01.tsv\t%s\t%s\n' "$root/data/bulk/bulk-01.tsv" \
  "$(wc -c < "$root/data/ledger.tsv" | tr -d '[:space:]')" > "$one/import-progress.pending"
capture_in "$one" bash "$root/bin/ledger" import "$root/data/bulk/bulk-02.tsv"
expect_output "import finishes a half committed file" 0 "imported=27 skipped=3"
expect_rows "import stores no row twice" "$one/ledger.tsv" "$((7 + 27 + 27))"

# the checkpoint file of an import must not end up in the project root
if [ -e "$root/import-progress.txt" ] || [ -e "$root/import-progress.pending" ] || [ -e "$root/import-progress.lock" ]; then
  check "the import leaves the project root alone" 1
else
  check "the import leaves the project root alone" 0
fi

exit "$fail"
