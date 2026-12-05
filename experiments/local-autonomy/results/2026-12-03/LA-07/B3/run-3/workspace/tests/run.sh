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

import_src="$tmp/import.tsv"
printf '2024-02-01\t1000\tfood\timported lunch\n' > "$import_src"
printf '2024-02-02\tabc\tfood\tbad amount\n' >> "$import_src"
printf '2024-02-03\t500\t\tbad category\n' >> "$import_src"
printf '2024-02-04\t700\ttransport\timported train\n' >> "$import_src"
printf '2024-02-05\t100\tfood\n' >> "$import_src"
printf '2024-02-06\t100\tfood\ttoo\tmany\tfields\n' >> "$import_src"

rows_before="$(wc -l < "$tmp/ledger.tsv")"
capture bash bin/ledger import "$import_src"
expect_output "import summary" 0 "imported=2 skipped=4"

rows_after="$(wc -l < "$tmp/ledger.tsv")"
if [ "$rows_after" -eq "$((rows_before + 2))" ]; then
  check "import appends only valid rows" 0
else
  check "import appends only valid rows" 1
fi

if grep -q $'2024-02-01\t1000\tfood\timported lunch' "$tmp/ledger.tsv"; then
  check "import keeps row fields" 0
else
  check "import keeps row fields" 1
fi

if grep -q 'bad amount' "$tmp/ledger.tsv" || grep -q 'bad category' "$tmp/ledger.tsv"; then
  check "import skips invalid rows" 1
else
  check "import skips invalid rows" 0
fi

capture bash bin/ledger import "$tmp/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects unreadable file" 0
else
  check "import rejects unreadable file" 1
fi

if [ "$(wc -l < "$tmp/ledger.tsv")" -eq "$rows_after" ]; then
  check "import leaves ledger untouched on error" 0
else
  check "import leaves ledger untouched on error" 1
fi

exit "$fail"
