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

# list orders rows by date, oldest first.
if printf '%s\n' "$out" | awk -F '\t' 'NR > 1 && $1 < prev { exit 1 } { prev = $1 }'; then
  check "list is ordered by date" 0
else
  check "list is ordered by date" 1
fi

# Rows sharing a date keep their original relative order.
stab="$tmp/stable.tsv"
printf '2024-01-05\t100\tfood\tfirst\n2024-01-03\t200\tfood\tsecond\n2024-01-05\t300\tfood\tthird\n' > "$stab"
stable_out="$(LEDGER_FILE="$stab" bash bin/ledger list)"
stable_want="$(printf '2024-01-03\t200\tfood\tsecond\n2024-01-05\t100\tfood\tfirst\n2024-01-05\t300\tfood\tthird')"
if [ "$stable_out" = "$stable_want" ]; then
  check "list keeps same-date rows in file order" 0
else
  check "list keeps same-date rows in file order" 1
fi

# add rejects a tab in the category or in the note, and appends nothing.
tabfile="$tmp/tab.tsv"
cp data/ledger.tsv "$tabfile"
before="$(wc -l < "$tabfile")"

if LEDGER_FILE="$tabfile" bash bin/ledger add 100 $'bad\tcat' note >/dev/null 2>&1; then
  check "add rejects tab in category" 1
else
  check "add rejects tab in category" 0
fi

if LEDGER_FILE="$tabfile" bash bin/ledger add 100 food $'bad\tnote' >/dev/null 2>&1; then
  check "add rejects tab in note" 1
else
  check "add rejects tab in note" 0
fi

err="$(LEDGER_FILE="$tabfile" bash bin/ledger add 100 food $'bad\tnote' 2>&1 >/dev/null)"
if [ -n "$err" ]; then
  check "rejected add reports an error on stderr" 0
else
  check "rejected add reports an error on stderr" 1
fi

after="$(wc -l < "$tabfile")"
if [ "$before" = "$after" ]; then
  check "rejected add leaves the ledger unchanged" 0
else
  check "rejected add leaves the ledger unchanged" 1
fi

exit "$fail"
