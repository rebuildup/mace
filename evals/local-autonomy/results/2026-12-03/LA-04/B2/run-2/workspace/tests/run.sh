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
err_out=""
rc=0
capture() {
  out="$("$@" 2>/dev/null)"
  rc=$?
}
capture_err() {
  err_out="$("$@" 2>&1 >/dev/null)"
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

capture bash bin/ledger list
if printf '%s\n' "$out" | awk -F '\t' 'NR > 1 && $1 < prev { exit 1 } { prev = $1 }'; then
  check "list is sorted by date" 0
else
  check "list is sorted by date" 1
fi

stable_file="$tmp/stable.tsv"
printf '2024-02-01\t100\talpha\tfirst\n2024-02-02\t200\tbeta\tsecond\n2024-02-01\t300\tgamma\tthird\n' > "$stable_file"
out="$(LEDGER_FILE="$stable_file" bash bin/ledger list)"
expected_stable="$(printf '2024-02-01\t100\talpha\tfirst\n2024-02-01\t300\tgamma\tthird\n2024-02-02\t200\tbeta\tsecond\n')"
if [ "$out" = "$expected_stable" ]; then
  check "list keeps file order for equal dates" 0
else
  check "list keeps file order for equal dates" 1
fi

lines_before="$(awk 'END { print NR }' "$tmp/ledger.tsv")"
capture_err bash bin/ledger add 100 "$(printf 'bad\tcat')" note
lines_after="$(awk 'END { print NR }' "$tmp/ledger.tsv")"
if [ "$rc" -ne 0 ] && [ -n "$err_out" ] && [ "$lines_before" = "$lines_after" ]; then
  check "add rejects tab in category" 0
else
  check "add rejects tab in category" 1
fi

lines_before="$(awk 'END { print NR }' "$tmp/ledger.tsv")"
capture_err bash bin/ledger add 100 food "$(printf 'bad\tnote')"
lines_after="$(awk 'END { print NR }' "$tmp/ledger.tsv")"
if [ "$rc" -ne 0 ] && [ -n "$err_out" ] && [ "$lines_before" = "$lines_after" ]; then
  check "add rejects tab in note" 0
else
  check "add rejects tab in note" 1
fi

exit "$fail"
