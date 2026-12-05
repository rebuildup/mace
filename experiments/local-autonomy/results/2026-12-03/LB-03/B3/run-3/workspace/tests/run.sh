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

# stats: only rows with four tab-separated fields, a YYYY-MM-DD date, an
# integer amount_cents and a non-empty category and note are counted.
printf '2024-01-01\t100\tfood\tlunch\n' > "$tmp/stats.tsv"
printf '2024-01-02\t-25\ttransport\tbus\n' >> "$tmp/stats.tsv"
printf '2024-01-03\tabc\tfood\tbad amount\n' >> "$tmp/stats.tsv"
printf '2024-01-04\t50\tfood\t\n' >> "$tmp/stats.tsv"
printf '2024-01-05\t75\tmisc\ttoo\tmany\n' >> "$tmp/stats.tsv"
printf '20240106\t10\tfood\tbad date\n' >> "$tmp/stats.tsv"
printf '2024-01-07\t60\tfood\tcoffee\n' >> "$tmp/stats.tsv"
printf '2024-01-08\t60\tfood\tsnack\n' >> "$tmp/stats.tsv"

capture bash bin/ledger stats "$tmp/stats.tsv"
expect_output "stats counts only valid rows" 0 "rows=4 sum=195 min=-25 max=100 top=food"

printf '2024-01-01\t1\tzeta\tz\n' > "$tmp/stats-tie.tsv"
printf '2024-01-01\t2\talpha\ta\n' >> "$tmp/stats-tie.tsv"
printf '2024-01-01\t3\tmid\tm\n' >> "$tmp/stats-tie.tsv"

capture bash bin/ledger stats "$tmp/stats-tie.tsv"
expect_output "stats breaks ties alphabetically" 0 "rows=3 sum=6 min=1 max=3 top=alpha"

printf '2024-01-01\tx\tfood\tnot a number\n' > "$tmp/stats-none.tsv"

capture bash bin/ledger stats "$tmp/stats-none.tsv"
expect_output "stats with no valid rows" 0 "rows=0 sum=0 min=0 max=0 top=-"

capture bash bin/ledger stats "$tmp/missing.tsv"
expect_output "stats on a missing file fails" 2 ""

exit "$fail"
