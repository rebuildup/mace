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

# export writes the active ledger rows to a file of the same TSV shape.
export_file="$tmp/export.tsv"
capture bash bin/ledger export "$export_file"
expect_output "export prints no summary" 0 ""

if [ -f "$export_file" ] && diff -q \
  <(awk '{ sub(/\r$/, ""); printf "%s\n", $0 }' "$tmp/ledger.tsv") \
  "$export_file" >/dev/null 2>&1; then
  check "export writes the active ledger rows" 0
else
  check "export writes the active ledger rows" 1
fi

ledger_total="$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
if [ "$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$export_file")" = "$ledger_total" ] \
  && [ "$(wc -l < "$export_file")" = "$(wc -l < "$tmp/ledger.tsv")" ]; then
  check "export keeps the ledger rows in the ledger format" 0
else
  check "export keeps the ledger rows in the ledger format" 1
fi

capture bash bin/ledger export "$tmp/nested/dir/export.tsv"
expect_output "export creates the target directory" 0 ""
if [ -f "$tmp/nested/dir/export.tsv" ]; then
  check "export writes into a new directory" 0
else
  check "export writes into a new directory" 1
fi

capture bash bin/ledger export
expect_output "export without a file argument fails" 2 ""

if LEDGER_FILE="$tmp/no-such-ledger.tsv" bash bin/ledger export "$tmp/never.tsv" >/dev/null 2>&1; then
  check "export fails without an active ledger" 1
else
  check "export fails without an active ledger" 0
fi

if [ -f "$tmp/never.tsv" ]; then
  check "export writes no file when it fails" 1
else
  check "export writes no file when it fails" 0
fi

exit "$fail"
