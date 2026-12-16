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

capture bash bin/ledger stats
expect_output "stats" 0 "$(printf 'rows\t7\namount\t9100\ncategories\t3\noldest\t2024-01-03\nnewest\t2024-01-09')"

capture bash bin/ledger add 500 test note
capture bash bin/ledger total test
expect_output "add then total" 0 "500"

capture bash bin/ledger stats
stats_rows="$(printf '%s\n' "$out" | awk -F '\t' '$1 == "rows" { print $2 }')"
stats_amount="$(printf '%s\n' "$out" | awk -F '\t' '$1 == "amount" { print $2 }')"
stats_categories="$(printf '%s\n' "$out" | awk -F '\t' '$1 == "categories" { print $2 }')"
if [ "$stats_rows" = "8" ] && [ "$stats_amount" = "9600" ] && [ "$stats_categories" = "4" ]; then
  check "stats reflects the active ledger file" 0
else
  check "stats reflects the active ledger file" 1
fi

capture bash bin/ledger list
if printf '%s\n' "$out" | awk -F '\t' '$3 == "food" { found = 1 } END { exit(found ? 0 : 1) }'; then
  check "list contains food entry" 0
else
  check "list contains food entry" 1
fi

exit "$fail"
