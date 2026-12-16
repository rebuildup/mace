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

# capture_err — like capture, but keeps stderr in $err and discards stdout.
capture_err() {
  err="$("$@" 2>&1 >/dev/null)"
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

# `list` is ordered by the date column ascending, and rows sharing a date
# keep their original relative order.
sample="$tmp/sample.tsv"
printf '2024-03-02\t100\tf\tb\n2024-03-01\t200\tf\ta\n2024-03-02\t300\tf\tc\n' > "$sample"
out="$(LEDGER_FILE="$sample" bash bin/ledger list 2>/dev/null)"
rc=$?
want="$(printf '2024-03-01\t200\tf\ta\n2024-03-02\t100\tf\tb\n2024-03-02\t300\tf\tc')"
expect_output "list sorted by date ascending (stable for equal dates)" 0 "$want"

# `add` rejects a tab in the category or in the note: complaint on stderr,
# non-zero exit status, and no row appended.
rows_before="$(wc -l < "$tmp/ledger.tsv")"
capture_err bash bin/ledger add 100 $'bad\tcat' note
if [ "$rc" -ne 0 ] && [ -n "$err" ]; then
  check "add rejects tab in category" 0
else
  check "add rejects tab in category" 1
fi

capture_err bash bin/ledger add 100 food $'bad\tnote'
if [ "$rc" -ne 0 ] && [ -n "$err" ]; then
  check "add rejects tab in note" 0
else
  check "add rejects tab in note" 1
fi

rows_after="$(wc -l < "$tmp/ledger.tsv")"
if [ "$rows_before" = "$rows_after" ]; then
  check "rejected adds left the ledger untouched" 0
else
  check "rejected adds left the ledger untouched" 1
fi

# A valid add still works and shows up in the total.
food_before="$(bash bin/ledger total food)"
capture bash bin/ledger add 100 food ok
capture bash bin/ledger total food
expect_output "valid add then total food" 0 "$((food_before + 100))"

exit "$fail"
