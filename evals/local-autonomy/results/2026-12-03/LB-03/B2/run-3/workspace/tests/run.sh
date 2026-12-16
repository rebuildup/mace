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

# stats: only rows passing the import validity rule are counted.
stats_file="$tmp/stats.tsv"
{
  printf '%s\t%s\t%s\t%s\n' '2024-01-05' '1200' 'food' 'lunch'
  printf '%s\t%s\t%s\t%s\n' '2024-01-06' '800' 'food' 'coffee'
  printf '%s\t%s\t%s\t%s\n' '2024-01-07' '2500' 'transport' 'train'
  printf '%s\t%s\t%s\t%s\n' '2024-01-08' '-300' 'food' 'refund'
  printf '%s\t%s\t%s\t%s\n' 'not-a-date' '100' 'food' 'bad date'
  printf '%s\t%s\t%s\t%s\n' '2024-01-09' 'abc' 'food' 'bad amount'
  printf '%s\t%s\t%s\t%s\n' '2024-01-10' '100' '' 'empty category'
  printf '%s\t%s\t%s\t%s\n' '2024-01-11' '100' 'food' ''
  printf '%s\t%s\t%s\t%s\t%s\n' '2024-01-12' '100' 'food' 'too' 'many fields'
} > "$stats_file"

capture bash bin/ledger stats "$stats_file"
expect_output "stats ignores invalid rows" 0 "rows=4 sum=4200 min=-300 max=2500 top=food"

tie_file="$tmp/stats-tie.tsv"
{
  printf '%s\t%s\t%s\t%s\n' '2024-01-05' '100' 'zeta' 'z'
  printf '%s\t%s\t%s\t%s\n' '2024-01-06' '100' 'alpha' 'a'
} > "$tie_file"

capture bash bin/ledger stats "$tie_file"
expect_output "stats breaks top ties alphabetically" 0 "rows=2 sum=200 min=100 max=100 top=alpha"

empty_file="$tmp/stats-empty.tsv"
: > "$empty_file"

capture bash bin/ledger stats "$empty_file"
expect_output "stats on empty file" 0 "rows=0 sum=0 min=0 max=0 top=-"

capture bash bin/ledger stats "$tmp/missing.tsv"
expect_output "stats on missing file fails" 2 ""

exit "$fail"
