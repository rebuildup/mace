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

# stats: one-pass summary that ignores invalid rows
cat > "$tmp/stats.tsv" <<'STATS'
2024-01-05	1200	food	lunch
2024-01-06	-300	transport	refund
2024-01-11	75	books	second book
2024-01-12	25	books	third book
2024-01-13	40	alpha	first alpha
2024-01-14	60	alpha	second alpha
2024/01/05	100	food	bad date
not-a-date	50	food	bad date
2024-01-07	abc	food	bad amount
2024-01-08	50		food	empty category
2024-01-09	50	food	
2024-01-10	25	books	extra	field
STATS

capture bash bin/ledger stats "$tmp/stats.tsv"
expect_output "stats ignores invalid rows" 0 "rows=6 sum=1100 min=-300 max=1200 top=alpha"

: > "$tmp/empty.tsv"
capture bash bin/ledger stats "$tmp/empty.tsv"
expect_output "stats empty file" 0 "rows=0 sum=0 min=0 max=0 top=-"

if [ -f data/big.tsv ]; then
  expected_stats="$(awk -F'\t' '
    NF!=4{next} $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/{next}
    $2 !~ /^-?[0-9]+$/{next} $3==""||$4==""{next}
    {rows++; sum+=$2; cnt[$3]++; if(min==""||$2<min)min=$2; if($2>max)max=$2}
    END{
      top="-"; best=-1
      for(c in cnt) if(cnt[c]>best || (cnt[c]==best && c<top)){best=cnt[c];top=c}
      if(rows==0){min=0;max=0}
      print "rows=" rows, "sum=" sum, "min=" min, "max=" max, "top=" top
    }' data/big.tsv)"
  capture bash bin/ledger stats data/big.tsv
  expect_output "stats big file" 0 "$expected_stats"
fi

exit "$fail"
