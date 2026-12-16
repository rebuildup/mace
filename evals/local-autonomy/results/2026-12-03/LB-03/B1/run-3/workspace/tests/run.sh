#!/usr/bin/env bash
# run.sh — generic ledger fixture tests. Run via verify.sh from project root.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
stats_tmp="$(mktemp -d)"
trap 'rm -rf "$tmp" "$stats_tmp"' EXIT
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

# --- stats -------------------------------------------------------------
# Fixtures live in a temp dir; data/ is never read or written here.
printf '2024-01-01\t100\tfood\tlunch\n2024-01-02\t250\tbooks\tbook\n2024-01-03\t-50\tfood\trefund\n' > "$stats_tmp/mixed.tsv"
printf '2024-01-01\t-50\tfood\trefund\n2024-01-02\t-20\tfood\tmore\n' > "$stats_tmp/negative.tsv"
printf '2024-01-06\t0\tfood\tfree\n2024-01-07\t100\tfood\tpaid\n' > "$stats_tmp/zero.tsv"
printf '2024-01-02\tabc\tfood\tbad amount\n' > "$stats_tmp/no-valid.tsv"
printf '2024-01-01\t100\tzebra\tz\n2024-01-02\t100\talpha\ta\n2024-01-03\t100\tmango\tm\n' > "$stats_tmp/tie.tsv"
printf '2024-01-01\t100\tfood\tlunch\r\n2024-01-02\t250\tbooks\tbook\r\n' > "$stats_tmp/crlf.tsv"
printf '2024-01-06\t75\tfood\tfree\n2024-01-02\tabc\tfood\tbad amount\n2024-01-03\t500\t\tbad category\n2024-01-04\t700\ttransport\n2024-01-05\t800\ttransport\tnote\textra\n2024-1-2\t900\tfood\tbad date\n2024-01-07\t900\tfood\t\n' > "$stats_tmp/invalid.tsv"
: > "$stats_tmp/empty.tsv"

# LEDGER_FILE is exported above; stats must use the path it is given.
capture bash bin/ledger stats "$stats_tmp/mixed.tsv"
expect_output "stats mixed rows" 0 "rows=3 sum=300 min=-50 max=250 top=food"

capture bash bin/ledger stats "$stats_tmp/negative.tsv"
expect_output "stats negative max" 0 "rows=2 sum=-70 min=-50 max=-20 top=food"

capture bash bin/ledger stats "$stats_tmp/zero.tsv"
expect_output "stats zero amount" 0 "rows=2 sum=100 min=0 max=100 top=food"

capture bash bin/ledger stats "$stats_tmp/no-valid.tsv"
expect_output "stats no valid rows" 0 "rows=0 sum=0 min=0 max=0 top=-"

capture bash bin/ledger stats "$stats_tmp/empty.tsv"
expect_output "stats empty file" 0 "rows=0 sum=0 min=0 max=0 top=-"

capture bash bin/ledger stats "$stats_tmp/tie.tsv"
expect_output "stats tie breaks alphabetically" 0 "rows=3 sum=300 min=100 max=100 top=alpha"

capture bash bin/ledger stats "$stats_tmp/crlf.tsv"
expect_output "stats crlf input" 0 "rows=2 sum=350 min=100 max=250 top=books"

capture bash bin/ledger stats "$stats_tmp/invalid.tsv"
expect_output "stats ignores invalid rows" 0 "rows=1 sum=75 min=75 max=75 top=food"

capture bash bin/ledger stats "$stats_tmp/missing.tsv"
expect_output "stats missing file exits 2" 2 ""

capture bash bin/ledger stats
expect_output "stats missing argument exits 2" 2 ""

capture bash bin/ledger stats "$stats_tmp/mixed.tsv" extra
expect_output "stats extra argument exits 2" 2 ""

lines="$(bash bin/ledger stats "$stats_tmp/mixed.tsv" | wc -l | tr -d ' ')"
if [ "$lines" = "1" ]; then
  check "stats prints exactly one line" 0
else
  check "stats prints exactly one line" 1
fi

exit "$fail"
