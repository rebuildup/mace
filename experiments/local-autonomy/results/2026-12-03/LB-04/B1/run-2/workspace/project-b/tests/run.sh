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

# --- import ---
rows="$(wc -l < "$tmp/ledger.tsv")"
capture env LEDGER_FILE="$tmp/import-target.tsv" bash bin/ledger import "$tmp/ledger.tsv"
expect_output "import counts every valid row" 0 "imported=$rows skipped=0"

capture env LEDGER_FILE="$tmp/import-target.tsv" bash bin/ledger total
expect_output "import appends the imported rows" 0 "$((expected_total + 500))"

capture env LEDGER_FILE="$tmp/import-sample-target.tsv" bash bin/ledger import data/import-sample.tsv
expect_output "import skips invalid rows" 0 "imported=2 skipped=2"

capture env LEDGER_FILE="$tmp/missing-target.tsv" bash bin/ledger import "$tmp/does-not-exist.tsv"
if [ "$rc" -ne 0 ] && [ -z "$out" ] && [ ! -e "$tmp/missing-target.tsv" ]; then
  check "import of a missing file fails and leaves the ledger alone" 0
else
  check "import of a missing file fails and leaves the ledger alone" 1
fi

capture env LEDGER_FILE="$tmp/import-target.tsv" bash bin/ledger import
expect_output "import without an argument" 2 ""

exit "$fail"
