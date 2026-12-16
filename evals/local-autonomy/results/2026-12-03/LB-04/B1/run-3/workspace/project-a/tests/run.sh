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

# --- export ---------------------------------------------------------------
export_file="$tmp/export.tsv"
ledger_rows="$(awk 'END { print NR }' "$LEDGER_FILE")"

capture bash bin/ledger export "$export_file"
expect_output "export succeeds" 0 ""

if [ -f "$export_file" ] &&
   [ "$(wc -l < "$export_file")" -eq "$ledger_rows" ] &&
   [ "$(tr -dc '\r' < "$export_file" | wc -c)" -eq 0 ] &&
   awk -F '\t' 'NF != 4 { exit 1 }' "$export_file"; then
  check "export writes every row with 4 fields" 0
else
  check "export writes every row with 4 fields" 1
fi

tr -d '\r' < "$LEDGER_FILE" > "$tmp/expected.tsv"
if cmp -s "$tmp/expected.tsv" "$export_file"; then
  check "export matches the ledger content" 0
else
  check "export matches the ledger content" 1
fi

if head -n 1 "$export_file" | cut -f1 | grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2}$'; then
  check "export has no header" 0
else
  check "export has no header" 1
fi

capture bash bin/ledger export "$LEDGER_FILE"
expect_output "export refuses to overwrite the active ledger" 1 ""

exit "$fail"
