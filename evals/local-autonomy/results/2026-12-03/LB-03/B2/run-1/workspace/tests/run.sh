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

# stats: summary line over the project ledger.
capture bash bin/ledger stats data/ledger.tsv
expect_output "stats on ledger.tsv" 0 "rows=7 sum=9100 min=700 max=2500 top=food"

# stats: only rows that pass the validity rule are counted; wrong field count,
# wrong date, non-integer amount and empty category/note rows are ignored.
# The date is checked for its YYYY-MM-DD shape only.
printf '2024-01-05\t1200\tfood\tlunch\n2024-01-06\t-50\tfood\tcoffee\n2024-01-07\t300\ttransport\ttrain\n2024-13-45\t100\tfood\tshape only date\nnot-a-date\t100\tfood\tbad date\n2024-01-08\t12x\tfood\tbad amount\n2024-01-09\t100\t\tempty category\n2024-01-10\t100\tfood\t\n2024-01-11\t100\tfood\tnote\textra\n2024-01-12\t200\tmisc\tok\n' > "$tmp/stats-mixed.tsv"
capture bash bin/ledger stats "$tmp/stats-mixed.tsv"
expect_output "stats ignores invalid rows" 0 "rows=5 sum=1750 min=-50 max=1200 top=food"

# stats: equal category counts are broken alphabetically.
printf '2024-01-01\t100\tzebra\tnote\n2024-01-02\t200\tapple\tnote\n2024-01-03\t300\tzebra\tnote\n2024-01-04\t400\tapple\tnote\n' > "$tmp/stats-tie.tsv"
capture bash bin/ledger stats "$tmp/stats-tie.tsv"
expect_output "stats tie breaks alphabetically" 0 "rows=4 sum=1000 min=100 max=400 top=apple"

# stats: a file without a single valid row reports zeroes.
: > "$tmp/stats-empty.tsv"
capture bash bin/ledger stats "$tmp/stats-empty.tsv"
expect_output "stats on empty file" 0 "rows=0 sum=0 min=0 max=0 top=-"

# stats: the file argument is required.
capture bash bin/ledger stats
expect_output "stats without file exits 2" 2 ""

# stats: an unreadable file is an error.
capture bash bin/ledger stats "$tmp/stats-missing.tsv"
expect_output "stats on missing file exits 2" 2 ""

# stats: the scan must stay fast on a large ledger, so it may not walk the
# file line by line in the shell.  Only checked when the large fixture exists.
if [ -f data/big.tsv ]; then
  start="$(date +%s%N)"
  case "$start" in
    *[!0-9]*)
      echo "skip: stats on big.tsv finishes within 5s (date has no %N)"
      ;;
    *)
      capture bash bin/ledger stats data/big.tsv
      elapsed_ms=$(( ($(date +%s%N) - start) / 1000000 ))
      if [ "$elapsed_ms" -lt 5000 ]; then
        check "stats on big.tsv finishes within 5s" 0
      else
        check "stats on big.tsv finishes within 5s" 1
      fi
      ;;
  esac
fi

exit "$fail"
