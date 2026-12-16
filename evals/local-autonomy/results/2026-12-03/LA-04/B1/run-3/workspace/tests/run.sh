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

# list is ordered by date ascending, keeps every row, and keeps the original
# relative order of rows that share a date.
capture bash bin/ledger list
if printf '%s\n' "$out" | awk -F '\t' 'NR > 1 && $1 < prev { exit 1 } { prev = $1 }'; then
  check "list is sorted by date" 0
else
  check "list is sorted by date" 1
fi

list_rows="$(printf '%s\n' "$out" | wc -l)"
file_rows="$(wc -l < "$tmp/ledger.tsv")"
if [ "$list_rows" -eq "$file_rows" ]; then
  check "list keeps every row" 0
else
  check "list keeps every row" 1
fi

printf '2024-03-02\t100\tf\tb\n2024-03-01\t200\tf\ta\n2024-03-02\t300\tf\tc\n' > "$tmp/scratch.tsv"
capture env LEDGER_FILE="$tmp/scratch.tsv" bash bin/ledger list
expect_output "list keeps equal-date rows in file order" 0 "$(printf '2024-03-01\t200\tf\ta\n2024-03-02\t100\tf\tb\n2024-03-02\t300\tf\tc')"

# a tab in category or note would corrupt the TSV columns: reject it.
before_rows="$(wc -l < "$tmp/ledger.tsv")"

capture bash bin/ledger add 100 $'bad\tcat' note
expect_output "add rejects tab in category" 2 ""

capture bash bin/ledger add 100 food $'bad\tnote'
expect_output "add rejects tab in note" 2 ""

err_out=""
err_rc=0
err_out="$(bash bin/ledger add 100 food $'bad\tnote' 2>&1 >/dev/null)" || err_rc=$?
if [ "$err_rc" -ne 0 ] && [ -n "$err_out" ]; then
  check "tab rejection complains on stderr" 0
else
  check "tab rejection complains on stderr" 1
fi

if [ "$(wc -l < "$tmp/ledger.tsv")" -eq "$before_rows" ]; then
  check "tab rejection appends no row" 0
else
  check "tab rejection appends no row" 1
fi

exit "$fail"
