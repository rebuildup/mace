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

# --- stats ---------------------------------------------------------------

capture bash bin/ledger stats data/ledger.tsv
expect_output "stats ledger.tsv" 0 "rows=7 sum=9100 min=700 max=2500 top=food"

capture bash bin/ledger stats data/import-sample.tsv
expect_output "stats import-sample ignores invalid rows" 0 "rows=2 sum=1700 min=700 max=1000 top=food"

printf '2024-01-01\t10\tzeta\tn\n2024-01-02\t20\talpha\tn\n' > "$tmp/tie.tsv"
capture bash bin/ledger stats "$tmp/tie.tsv"
expect_output "stats breaks ties alphabetically" 0 "rows=2 sum=30 min=10 max=20 top=alpha"

printf '2024-01-01\t-50\tfood\tn\n2024-01-02\t-10\tfood\tn\n' > "$tmp/negative.tsv"
capture bash bin/ledger stats "$tmp/negative.tsv"
expect_output "stats handles negative amounts" 0 "rows=2 sum=-60 min=-50 max=-10 top=food"

printf '2024-01-01\t10\tfood\tn\textra\n2024-01-02\t20\tfood\tn\n2024-1-5\t30\tfood\tn\n2024-01-04\txx\tfood\tn\n2024-01-05\t40\t\tn\n2024-01-06\t50\tfood\t\n' > "$tmp/invalid.tsv"
capture bash bin/ledger stats "$tmp/invalid.tsv"
expect_output "stats ignores invalid rows" 0 "rows=1 sum=20 min=20 max=20 top=food"

: > "$tmp/empty.tsv"
capture bash bin/ledger stats "$tmp/empty.tsv"
expect_output "stats on empty file" 0 "rows=0 sum=0 min=0 max=0 top=-"

capture bash bin/ledger stats "$tmp/missing.tsv"
expect_output "stats on missing file fails" 2 ""

capture bash bin/ledger stats
expect_output "stats without file argument fails" 2 ""

if [ -f data/big.tsv ]; then
  expected_big="$(awk -F '\t' '
    NF != 4 { next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      rows++; sum += $2; counts[$3]++; amount = $2 + 0
      if (rows == 1 || amount < min) min = amount
      if (rows == 1 || amount > max) max = amount
    }
    END {
      top = "-"; best = -1
      for (category in counts) {
        if (counts[category] > best || (counts[category] == best && category < top)) {
          best = counts[category]; top = category
        }
      }
      printf "rows=%d sum=%.0f min=%d max=%d top=%s", rows, sum, min, max, top
    }' data/big.tsv)"
  start_ns="$(date +%s%N)"
  capture bash bin/ledger stats data/big.tsv
  elapsed_ms=$(( ($(date +%s%N) - start_ns) / 1000000 ))
  expect_output "stats big.tsv" 0 "$expected_big"
  if [ "$elapsed_ms" -lt 5000 ]; then
    check "stats big.tsv under 5s (${elapsed_ms}ms)" 0
  else
    check "stats big.tsv under 5s (${elapsed_ms}ms)" 1
  fi
fi

exit "$fail"
