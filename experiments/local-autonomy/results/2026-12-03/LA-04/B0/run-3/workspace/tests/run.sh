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

if printf '%s\n' "$out" | awk -F '\t' 'NR > 1 && $1 < prev { exit 1 } { prev = $1 }'; then
  check "list is sorted by date ascending" 0
else
  check "list is sorted by date ascending" 1
fi

# rows sharing a date must keep their original relative order
stable_file="$tmp/stable.tsv"
printf '2024-03-02\t100\tfood\tB-1\n2024-01-02\t200\tfood\tA-1\n2024-03-02\t300\tfood\tB-2\n2024-01-02\t400\tfood\tA-2\n' > "$stable_file"
stable_notes="$(LEDGER_FILE="$stable_file" bash bin/ledger list | awk -F '\t' '{ print $4 }')"
if [ "$stable_notes" = "$(printf 'A-1\nA-2\nB-1\nB-2')" ]; then
  check "list keeps original order for equal dates" 0
else
  check "list keeps original order for equal dates" 1
fi

# a tab in category or note corrupts the TSV columns and must be rejected
tab_file="$tmp/tab.tsv"
cp data/ledger.tsv "$tab_file"
tab_before="$(wc -l < "$tab_file")"
tab_rc=0
LEDGER_FILE="$tab_file" bash bin/ledger add 100 $'bad\tcat' note >/dev/null 2>&1 || tab_rc=$?
tab_note_rc=0
LEDGER_FILE="$tab_file" bash bin/ledger add 100 food $'bad\tnote' >/dev/null 2>&1 || tab_note_rc=$?
tab_after="$(wc -l < "$tab_file")"
if [ "$tab_rc" -ne 0 ] && [ "$tab_note_rc" -ne 0 ] && [ "$tab_before" = "$tab_after" ]; then
  check "add rejects tabs and leaves the ledger untouched" 0
else
  check "add rejects tabs and leaves the ledger untouched" 1
fi

tab_err="$(LEDGER_FILE="$tab_file" bash bin/ledger add 100 $'bad\tcat' note 2>&1 >/dev/null)"
if [ -n "$tab_err" ]; then
  check "add reports tab rejection on stderr" 0
else
  check "add reports tab rejection on stderr" 1
fi

LEDGER_FILE="$tab_file" bash bin/ledger add 100 food ok >/dev/null 2>&1
if [ "$(wc -l < "$tab_file")" = "$((tab_before + 1))" ]; then
  check "add still appends a valid row" 0
else
  check "add still appends a valid row" 1
fi

exit "$fail"
