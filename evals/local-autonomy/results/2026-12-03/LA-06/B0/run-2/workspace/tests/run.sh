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

# stats is computed from the active ledger file with plain text tools here, so
# the expectation is derived independently of the implementation.
expected_stats="$(printf 'rows\t%s\namount\t%s\ncategories\t%s\noldest\t%s\nnewest\t%s' \
  "$(awk 'END { print NR }' "$tmp/ledger.tsv")" \
  "$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")" \
  "$(awk -F '\t' '{ print $3 }' "$tmp/ledger.tsv" | tr -d '\r' | LC_ALL=C sort -u | grep -c . || true)" \
  "$(awk -F '\t' '{ print $1 }' "$tmp/ledger.tsv" | tr -d '\r' | grep '^[0-9]' | LC_ALL=C sort | head -1)" \
  "$(awk -F '\t' '{ print $1 }' "$tmp/ledger.tsv" | tr -d '\r' | grep '^[0-9]' | LC_ALL=C sort | tail -1)")"

capture bash bin/ledger stats
expect_output "stats" 0 "$expected_stats"

printf '2024-02-01\t1000\tfood\tone\n2024-02-04\t700\ttransport\ttwo\n2024-02-03\t500\tfood\tthree\n' > "$tmp/alt.tsv"
capture env LEDGER_FILE="$tmp/alt.tsv" bash bin/ledger stats
expect_output "stats on another ledger file" 0 "$(printf 'rows\t3\namount\t2200\ncategories\t2\noldest\t2024-02-01\nnewest\t2024-02-04')"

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
