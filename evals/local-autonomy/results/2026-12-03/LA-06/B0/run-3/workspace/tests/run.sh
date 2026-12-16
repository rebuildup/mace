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

# stats is checked against a pristine copy of data/ledger.tsv, so that the
# "add" test below cannot influence it.
cp data/ledger.tsv "$tmp/pristine.tsv"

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

# stats_of <file> — run "ledger stats" against an explicit ledger file.
stats_of() {
  LEDGER_FILE="$1" bash bin/ledger stats
}

capture stats_of "$tmp/pristine.tsv"
expect_output "stats" 0 $'rows\t7\namount\t9100\ncategories\t3\noldest\t2024-01-03\nnewest\t2024-01-09'

# The shipped ledger is CRLF terminated, the same rows with LF terminators
# have to give the same summary.
tr -d '\r' < data/ledger.tsv > "$tmp/lf.tsv"
capture stats_of "$tmp/lf.tsv"
expect_output "stats reads CRLF and LF the same" 0 $'rows\t7\namount\t9100\ncategories\t3\noldest\t2024-01-03\nnewest\t2024-01-09'

alt="$tmp/alt.tsv"
printf '2024-02-01\t1000\tfood\tlunch\n2024-02-10\t400\ttravel\tbus\n' > "$alt"
capture stats_of "$alt"
expect_output "stats uses LEDGER_FILE" 0 $'rows\t2\namount\t1400\ncategories\t2\noldest\t2024-02-01\nnewest\t2024-02-10'

# data/import-sample.tsv holds two malformed rows: a non numeric amount and
# a missing category. Both are still rows, they are only skipped by the
# aggregation that needs the missing field.
capture stats_of "$PWD/data/import-sample.tsv"
expect_output "stats tolerates malformed rows" 0 $'rows\t4\namount\t2200\ncategories\t2\noldest\t2024-02-01\nnewest\t2024-02-04'

: > "$tmp/empty.tsv"
capture stats_of "$tmp/empty.tsv"
expect_output "stats on an empty ledger" 0 $'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t'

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
