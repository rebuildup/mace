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
expected_food_rows="$(awk -F '\t' '$3 == "food" { n++ } END { print n + 0 }' "$tmp/ledger.tsv")"
expected_transport_rows="$(awk -F '\t' '$3 == "transport" { n++ } END { print n + 0 }' "$tmp/ledger.tsv")"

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

capture bash bin/ledger report food
expect_output "report food" 0 "$(printf '%s\t%s\t%s' food "$expected_food" "$expected_food_rows")"

capture bash bin/ledger report transport
expect_output "report transport" 0 "$(printf '%s\t%s\t%s' transport "$expected_transport" "$expected_transport_rows")"

capture bash bin/ledger report unknown-category
expect_output "report unknown category prints 0 and 0" 0 "$(printf '%s\t0\t0' unknown-category)"

report_err="$(bash bin/ledger report food 2>&1 >/dev/null)"
if [ -z "$report_err" ]; then
  check "report writes nothing to stderr" 0
else
  check "report writes nothing to stderr" 1
fi

capture bash bin/ledger report
expect_output "report without category is a usage error" 2 ""

capture bash bin/ledger add 500 test note
capture bash bin/ledger total test
expect_output "add then total" 0 "500"

capture bash bin/ledger report test
expect_output "report counts newly added row" 0 "$(printf '%s\t%s\t%s' test 500 1)"

capture bash bin/ledger list
if printf '%s\n' "$out" | awk -F '\t' '$3 == "food" { found = 1 } END { exit(found ? 0 : 1) }'; then
  check "list contains food entry" 0
else
  check "list contains food entry" 1
fi

exit "$fail"
