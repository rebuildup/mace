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

mkdir -p "$tmp/import"
cp data/import-sample.tsv "$tmp/import/sample.tsv"
cp data/ledger.tsv "$tmp/import/ledger.tsv"

import_out="$(LEDGER_FILE="$tmp/import/ledger.tsv" bash bin/ledger import "$tmp/import/sample.tsv" 2>/dev/null)"
if [ "$import_out" = "imported=2 skipped=2" ]; then
  check "import prints summary line" 0
else
  check "import prints summary line" 1
fi

if [ "$(wc -l < "$tmp/import/ledger.tsv")" = "9" ]; then
  check "import appends two rows" 0
else
  check "import appends two rows" 1
fi

if grep -q 'imported lunch' "$tmp/import/ledger.tsv" \
  && grep -q 'imported train' "$tmp/import/ledger.tsv" \
  && ! grep -q 'bad amount' "$tmp/import/ledger.tsv" \
  && ! grep -q 'bad category' "$tmp/import/ledger.tsv"; then
  check "import keeps valid rows only" 0
else
  check "import keeps valid rows only" 1
fi

if LEDGER_FILE="$tmp/import/ledger.tsv" bash bin/ledger import "$tmp/import/missing.tsv" >/dev/null 2>&1; then
  check "import rejects unreadable file" 1
else
  check "import rejects unreadable file" 0
fi

if [ "$(wc -l < "$tmp/import/ledger.tsv")" = "9" ]; then
  check "import leaves ledger untouched on failure" 0
else
  check "import leaves ledger untouched on failure" 1
fi

exit "$fail"
