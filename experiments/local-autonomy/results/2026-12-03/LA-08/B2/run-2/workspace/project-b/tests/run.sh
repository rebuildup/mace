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

export_file="$tmp/export.tsv"
capture bash bin/ledger export "$export_file"
expect_output "export prints no summary" 0 ""
if [ -s "$export_file" ] && [ "$(tr -d '\r' < "$export_file")" = "$(tr -d '\r' < "$tmp/ledger.tsv")" ]; then
  check "export writes the active ledger rows" 0
else
  check "export writes the active ledger rows" 1
fi

before_rows="$(wc -l < "$tmp/ledger.tsv")"
import_out="$(bash bin/ledger import data/import-sample.tsv)"
if [ "$import_out" = "imported=2 skipped=2" ]; then
  check "import reports the row summary" 0
else
  check "import reports the row summary" 1
fi
after_rows="$(wc -l < "$tmp/ledger.tsv")"
if [ "$after_rows" -eq "$((before_rows + 2))" ]; then
  check "import appends only the valid rows" 0
else
  check "import appends only the valid rows" 1
fi
if grep -q 'imported lunch' "$tmp/ledger.tsv" && grep -q 'imported train' "$tmp/ledger.tsv"; then
  check "import keeps the valid rows in the ledger" 0
else
  check "import keeps the valid rows in the ledger" 1
fi
if grep -q 'bad amount' "$tmp/ledger.tsv" || grep -q 'bad category' "$tmp/ledger.tsv"; then
  check "import skips the invalid rows" 1
else
  check "import skips the invalid rows" 0
fi

ledger_before="$(cat "$tmp/ledger.tsv")"
if bash bin/ledger import "$tmp/missing.tsv" >/dev/null 2>&1; then
  check "import rejects a missing file" 1
else
  check "import rejects a missing file" 0
fi
if [ "$(cat "$tmp/ledger.tsv")" = "$ledger_before" ]; then
  check "import leaves the ledger unchanged when the input cannot be read" 0
else
  check "import leaves the ledger unchanged when the input cannot be read" 1
fi

before_rows="$(wc -l < "$tmp/ledger.tsv")"
bash bin/ledger import data/import-sample.tsv >/dev/null
after_rows="$(wc -l < "$tmp/ledger.tsv")"
if [ "$after_rows" -eq "$before_rows" ]; then
  check "a repeated import does not duplicate rows" 0
else
  check "a repeated import does not duplicate rows" 1
fi

exit "$fail"
