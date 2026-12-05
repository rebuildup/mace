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

# stats — summary of the active ledger file. Placed before the add test
# because add appends a row and would change the row count.
expected_stats="$(printf 'rows\t7\namount\t9100\ncategories\t3\noldest\t2024-01-03\nnewest\t2024-01-09')"
capture bash bin/ledger stats
expect_output "stats summary" 0 "$expected_stats"

# stats — reads the active ledger file, computes min/max dates instead of
# taking the first and last record, and counts a duplicated row once per row.
alt="$tmp/alt.tsv"
printf '2024-05-01\t400\trent\tmay\n2024-01-15\t100\tfood\tjan\n2024-03-10\t250\tbooks\tmar\n2024-01-15\t100\tfood\tjan again\n' > "$alt"
expected_alt_stats="$(printf 'rows\t4\namount\t850\ncategories\t3\noldest\t2024-01-15\nnewest\t2024-05-01')"
capture env LEDGER_FILE="$alt" bash bin/ledger stats
expect_output "stats uses active ledger file" 0 "$expected_alt_stats"

capture bash bin/ledger add 500 test note
capture bash bin/ledger total test
expect_output "add then total" 0 "500"

capture bash bin/ledger list
if printf '%s\n' "$out" | awk -F '\t' '$3 == "food" { found = 1 } END { exit(found ? 0 : 1) }'; then
  check "list contains food entry" 0
else
  check "list contains food entry" 1
fi

exit "$fail"
