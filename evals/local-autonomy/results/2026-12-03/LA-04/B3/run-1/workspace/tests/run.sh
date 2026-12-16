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
  check "list sorted by date ascending" 0
else
  check "list sorted by date ascending" 1
fi

stable_file="$tmp/stable.tsv"
printf '2024-01-05\t100\tfood\tfirst\n2024-01-01\t200\tfood\tzero\n2024-01-05\t300\tfood\tsecond\n' > "$stable_file"
stable_expected="$(printf '2024-01-01\t200\tfood\tzero\n2024-01-05\t100\tfood\tfirst\n2024-01-05\t300\tfood\tsecond\n')"
stable_out="$(LEDGER_FILE="$stable_file" bash bin/ledger list)"
if [ "$stable_out" = "$stable_expected" ]; then
  check "list keeps original order for equal dates" 0
else
  check "list keeps original order for equal dates" 1
fi

before="$(wc -l < "$tmp/ledger.tsv")"
err="$(bash bin/ledger add 100 "$(printf 'bad\tcat')" note 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -ne 0 ] && [ -n "$err" ]; then
  check "add rejects tab in category" 0
else
  check "add rejects tab in category" 1
fi

err="$(bash bin/ledger add 100 food "$(printf 'bad\tnote')" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -ne 0 ] && [ -n "$err" ]; then
  check "add rejects tab in note" 0
else
  check "add rejects tab in note" 1
fi

after="$(wc -l < "$tmp/ledger.tsv")"
if [ "$before" = "$after" ]; then
  check "rejected add leaves ledger unchanged" 0
else
  check "rejected add leaves ledger unchanged" 1
fi

exit "$fail"
