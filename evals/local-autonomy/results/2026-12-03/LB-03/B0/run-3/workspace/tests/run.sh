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

capture bash bin/ledger stats data/ledger.tsv
expect_output "stats ledger.tsv" 0 "rows=7 sum=9100 min=700 max=2500 top=food"

printf 'not-a-date\t100\tfood\tnote\n2024-02-01\tabc\tfood\tnote\n2024-02-03\t500\t\tnote\n2024-02-04\t700\tfood\tnote\n' > "$tmp/invalid.tsv"
capture bash bin/ledger stats "$tmp/invalid.tsv"
expect_output "stats ignores invalid rows" 0 "rows=1 sum=700 min=700 max=700 top=food"

printf '2024-02-01\t500\tfood\tok\n2024-02-02\t700\tfood\tok\n2024-02-03\t900\talpha\tok\n' > "$tmp/mixed.tsv"
capture bash bin/ledger stats "$tmp/mixed.tsv"
expect_output "stats top category" 0 "rows=3 sum=2100 min=500 max=900 top=food"

printf '2024-02-01\t500\tzeta\tok\n2024-02-02\t700\talpha\tok\n' > "$tmp/tie.tsv"
capture bash bin/ledger stats "$tmp/tie.tsv"
expect_output "stats top tie breaks alphabetically" 0 "rows=2 sum=1200 min=500 max=700 top=alpha"

: > "$tmp/empty.tsv"
capture bash bin/ledger stats "$tmp/empty.tsv"
expect_output "stats empty file" 0 "rows=0 sum=0 min=0 max=0 top=-"

exit "$fail"
