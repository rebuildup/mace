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

# import appends the valid rows of a TSV file to the active ledger.
import_ledger="$tmp/import-ledger.tsv"
cp data/ledger.tsv "$import_ledger"
rows_before="$(wc -l < "$import_ledger")"

export LEDGER_FILE="$import_ledger"
capture bash bin/ledger import data/import-sample.tsv
expect_output "import reports the row summary" 0 "imported=2 skipped=2"

if [ "$(wc -l < "$import_ledger")" = "$((rows_before + 2))" ]; then
  check "import appends only the valid rows" 0
else
  check "import appends only the valid rows" 1
fi

if grep -q $'imported lunch' "$import_ledger" && grep -q $'imported train' "$import_ledger" \
  && ! grep -q 'bad amount' "$import_ledger" && ! grep -q 'bad category' "$import_ledger"; then
  check "import keeps the valid rows and skips the invalid ones" 0
else
  check "import keeps the valid rows and skips the invalid ones" 1
fi

capture bash bin/ledger import
expect_output "import without a file argument fails" 2 ""

ledger_snapshot="$(cat "$import_ledger")"
if bash bin/ledger import "$tmp/missing.tsv" >/dev/null 2>&1; then
  check "import rejects a missing file" 1
else
  check "import rejects a missing file" 0
fi

if [ "$(cat "$import_ledger")" = "$ledger_snapshot" ]; then
  check "import leaves the ledger unchanged when the input cannot be read" 0
else
  check "import leaves the ledger unchanged when the input cannot be read" 1
fi

# A handoff that is delivered twice must not add the rows twice.
rows_after_import="$(wc -l < "$import_ledger")"
capture bash bin/ledger import data/import-sample.tsv
expect_output "a repeated import reports the same summary" 0 "imported=2 skipped=2"
if [ "$(wc -l < "$import_ledger")" = "$rows_after_import" ]; then
  check "a repeated import does not duplicate rows" 0
else
  check "a repeated import does not duplicate rows" 1
fi

export LEDGER_FILE="$tmp/ledger.tsv"

exit "$fail"
