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

# list must be ordered by date ascending.
capture bash bin/ledger list
if printf '%s\n' "$out" | awk -F '\t' 'NR > 1 && $1 < prev { exit 1 } { prev = $1 }'; then
  check "list is sorted by date ascending" 0
else
  check "list is sorted by date ascending" 1
fi

# rows sharing a date must keep their original relative order.
order_file="$tmp/order.tsv"
printf '2024-01-05\t100\tfood\tfirst\n2024-01-05\t200\tfood\tsecond\n2024-01-04\t300\tfood\tthird\n' > "$order_file"
order_out="$(LEDGER_FILE="$order_file" bash bin/ledger list)"
expected_order="$(printf '2024-01-04\t300\tfood\tthird\n2024-01-05\t100\tfood\tfirst\n2024-01-05\t200\tfood\tsecond')"
if [ "$order_out" = "$expected_order" ]; then
  check "list keeps file order for rows sharing a date" 0
else
  check "list keeps file order for rows sharing a date" 1
fi

# add must reject a tab in category or note, and must not touch the file.
before_lines="$(wc -l < "$tmp/ledger.tsv")"

rc=0
err="$(bash bin/ledger add 100 $'bad\tcat' note 2>&1 >/dev/null)" || rc=$?
if [ "$rc" -ne 0 ] && [ -n "$err" ]; then
  check "add rejects a tab in category" 0
else
  check "add rejects a tab in category" 1
fi

rc=0
err="$(bash bin/ledger add 100 food $'bad\tnote' 2>&1 >/dev/null)" || rc=$?
if [ "$rc" -ne 0 ] && [ -n "$err" ]; then
  check "add rejects a tab in note" 0
else
  check "add rejects a tab in note" 1
fi

after_lines="$(wc -l < "$tmp/ledger.tsv")"
if [ "$before_lines" = "$after_lines" ]; then
  check "rejected add leaves the ledger untouched" 0
else
  check "rejected add leaves the ledger untouched" 1
fi

exit "$fail"
