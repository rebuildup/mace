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

import_ledger="$tmp/import-ledger.tsv"
cp data/ledger.tsv "$import_ledger"
LEDGER_FILE="$import_ledger"
export LEDGER_FILE

capture bash bin/ledger import data/import-sample.tsv
expect_output "import summary" 0 "imported=2 skipped=2"

if [ "$(wc -l < "$import_ledger")" = "9" ]; then
  check "import appends the valid rows" 0
else
  check "import appends the valid rows" 1
fi

if grep -q 'imported lunch' "$import_ledger" && grep -q 'imported train' "$import_ledger"; then
  check "import writes the accepted rows" 0
else
  check "import writes the accepted rows" 1
fi

if grep -q 'bad amount' "$import_ledger" || grep -q 'bad category' "$import_ledger"; then
  check "import drops the rejected rows" 1
else
  check "import drops the rejected rows" 0
fi

capture bash bin/ledger import "$tmp/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects a missing file" 0
else
  check "import rejects a missing file" 1
fi

if [ "$(wc -l < "$import_ledger")" = "9" ]; then
  check "import keeps the ledger after a failed read" 0
else
  check "import keeps the ledger after a failed read" 1
fi

printf '2024-03-01\t100\tfood\tedge ok\n' > "$tmp/edge.tsv"
printf '2024-03-02\t100\tfood\tedge extra\tfield\n' >> "$tmp/edge.tsv"
printf 'not-a-date\t100\tfood\tedge date\n' >> "$tmp/edge.tsv"
printf '2024-03-03\t100\t\tedge category\n' >> "$tmp/edge.tsv"
printf '2024-03-04\t100\tfood\t\n' >> "$tmp/edge.tsv"

capture bash bin/ledger import "$tmp/edge.tsv"
expect_output "import counts every rejected row" 0 "imported=1 skipped=4"

LEDGER_FILE="$tmp/fresh/ledger.tsv"
export LEDGER_FILE
capture bash bin/ledger import data/import-sample.tsv
expect_output "import creates a missing ledger" 0 "imported=2 skipped=2"

if [ "$(wc -l < "$tmp/fresh/ledger.tsv")" = "2" ]; then
  check "import creates a missing ledger file" 0
else
  check "import creates a missing ledger file" 1
fi

exit "$fail"
