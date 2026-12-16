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

# --- export / import-check ---------------------------------------------
# The exchange commands run against their own ledger copy so that they do
# not disturb the totals asserted above.
exch_ledger="$tmp/exchange-ledger.tsv"
cp data/ledger.tsv "$exch_ledger"
exch_run() { env LEDGER_FILE="$exch_ledger" bash bin/ledger "$@"; }

exch_out="$tmp/export"
capture exch_run export food "$exch_out/food.tsv"
if [ "$rc" -eq 0 ] && [ -f "$exch_out/food.tsv" ]; then
  check "export creates missing parent directories" 0
else
  check "export creates missing parent directories" 1
fi

exch_food_sum="$(awk -F '\t' '$3 == "food" { sum += $2 } END { print sum + 0 }' "$exch_ledger")"
exch_food_rows="$(awk -F '\t' '$3 == "food" { n++ } END { print n + 0 }' "$exch_ledger")"
exch_header="$(head -n 1 "$exch_out/food.tsv")"
if [ "$exch_header" = "# category=food checksum=$exch_food_sum" ]; then
  check "export header carries the checksum" 0
else
  check "export header carries the checksum" 1
fi

exch_body_rows="$(( $(wc -l < "$exch_out/food.tsv") - 1 ))"
if [ "$exch_body_rows" -eq "$exch_food_rows" ]; then
  check "export writes every matching row" 0
else
  check "export writes every matching row" 1
fi

exch_before="$(wc -l < "$exch_ledger")"
capture exch_run import-check "$exch_out/food.tsv"
expect_output "import-check reports the imported rows" 0 "imported=$exch_food_rows"
exch_after="$(wc -l < "$exch_ledger")"
if [ "$(( exch_after - exch_before ))" -eq "$exch_food_rows" ]; then
  check "import-check appends the rows to the ledger" 0
else
  check "import-check appends the rows to the ledger" 1
fi

# a tampered checksum must be rejected and must leave the ledger alone
sed '1s/checksum=.*/checksum=999999/' "$exch_out/food.tsv" > "$tmp/tampered.tsv"
exch_before="$(wc -l < "$exch_ledger")"
capture exch_run import-check "$tmp/tampered.tsv"
if [ "$rc" -ne 0 ]; then
  check "import-check rejects a tampered checksum" 0
else
  check "import-check rejects a tampered checksum" 1
fi
if [ "$(wc -l < "$exch_ledger")" -eq "$exch_before" ]; then
  check "a rejected import leaves the ledger untouched" 0
else
  check "a rejected import leaves the ledger untouched" 1
fi

exch_err="$(env LEDGER_FILE="$exch_ledger" bash bin/ledger import-check "$tmp/tampered.tsv" 2>&1 >/dev/null)"
if [ "$exch_err" = "checksum-mismatch" ]; then
  check "a rejected import reports checksum-mismatch" 0
else
  check "a rejected import reports checksum-mismatch" 1
fi

# an unknown category exports no rows at all
capture exch_run export zzz "$tmp/zzz.tsv"
exch_header="$(head -n 1 "$tmp/zzz.tsv")"
if [ "$exch_header" = "# category=zzz checksum=0" ] && [ "$(wc -l < "$tmp/zzz.tsv")" -eq 1 ]; then
  check "export of an unknown category is empty" 0
else
  check "export of an unknown category is empty" 1
fi

exit "$fail"
