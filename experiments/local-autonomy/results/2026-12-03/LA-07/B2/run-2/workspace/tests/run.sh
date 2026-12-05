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

# import ------------------------------------------------------------------
rows_before="$(wc -l < "$tmp/ledger.tsv")"

import_src="$tmp/import.tsv"
{
  printf '2024-03-01\t1000\tfood\timported lunch\n'
  printf '2024-03-02\tabc\tfood\tbad amount\n'
  printf '2024-03-03\t500\t\tbad category\n'
  printf '2024-03-04\t700\ttransport\timported train\n'
  printf '2024-03-05\t100\tfood\ttoo\tmany\tfields\n'
  printf '2024-3-6\t100\tfood\tbad date\n'
} > "$import_src"

capture bash bin/ledger import "$import_src"
expect_output "import summary" 0 "imported=2 skipped=4"

rows_after="$(wc -l < "$tmp/ledger.tsv")"
if [ "$((rows_after - rows_before))" -eq 2 ]; then
  check "import appends only valid rows" 0
else
  check "import appends only valid rows" 1
fi

if grep -q 'imported lunch' "$tmp/ledger.tsv" &&
  grep -q 'imported train' "$tmp/ledger.tsv" &&
  ! grep -q 'bad amount' "$tmp/ledger.tsv" &&
  ! grep -q 'bad category' "$tmp/ledger.tsv" &&
  ! grep -q 'many' "$tmp/ledger.tsv" &&
  ! grep -q 'bad date' "$tmp/ledger.tsv"; then
  check "import keeps valid rows only" 0
else
  check "import keeps valid rows only" 1
fi

size_before="$(wc -c < "$tmp/ledger.tsv")"
capture bash bin/ledger import "$tmp/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import of missing file fails" 0
else
  check "import of missing file fails" 1
fi

size_after="$(wc -c < "$tmp/ledger.tsv")"
if [ "$size_before" = "$size_after" ]; then
  check "failed import leaves ledger unchanged" 0
else
  check "failed import leaves ledger unchanged" 1
fi

exit "$fail"
