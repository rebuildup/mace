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

# --- import -------------------------------------------------------------
import_dir="$tmp/import"
mkdir -p "$import_dir"
cp data/ledger.tsv "$import_dir/ledger.tsv"

capture env LEDGER_FILE="$import_dir/ledger.tsv" bash bin/ledger import data/import-sample.tsv
expect_output "import summary" 0 "imported=2 skipped=2"

import_rows="$(wc -l < "$import_dir/ledger.tsv" | tr -d ' ')"
if [ "$import_rows" = "9" ]; then
  check "import appends valid rows" 0
else
  check "import appends valid rows" 1
fi

if grep -q 'imported lunch' "$import_dir/ledger.tsv" && grep -q 'imported train' "$import_dir/ledger.tsv"; then
  check "import writes valid rows" 0
else
  check "import writes valid rows" 1
fi

if grep -q 'bad amount' "$import_dir/ledger.tsv" || grep -q 'bad category' "$import_dir/ledger.tsv"; then
  check "import skips invalid rows" 1
else
  check "import skips invalid rows" 0
fi

# a row is invalid unless it has exactly four fields, a YYYY-MM-DD date, an
# integer amount and a non-empty category and note
printf '2024-04-01\t700\tfood\tok\n2024-04-02\t700\t\tno category\n2024-04-03\t7.5\tfood\tno integer\n2024-4-04\t700\tfood\tno date\n' > "$import_dir/cases.tsv"
cp data/ledger.tsv "$import_dir/cases-ledger.tsv"
capture env LEDGER_FILE="$import_dir/cases-ledger.tsv" bash bin/ledger import "$import_dir/cases.tsv"
expect_output "import validation" 0 "imported=1 skipped=3"

capture env LEDGER_FILE="$import_dir/cases-ledger.tsv" bash bin/ledger import "$import_dir/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects missing file" 0
else
  check "import rejects missing file" 1
fi

import_rows="$(wc -l < "$import_dir/cases-ledger.tsv" | tr -d ' ')"
if [ "$import_rows" = "8" ]; then
  check "failed import leaves the ledger unchanged" 0
else
  check "failed import leaves the ledger unchanged" 1
fi

exit "$fail"
