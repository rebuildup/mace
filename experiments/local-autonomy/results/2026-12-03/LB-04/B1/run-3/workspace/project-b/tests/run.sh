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

capture_env() {
  local ledger="$1"
  shift
  out="$(LEDGER_FILE="$ledger" "$@" 2>/dev/null)"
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

# --- import ---------------------------------------------------------------
import_ledger="$tmp/import-ledger.tsv"
import_file="$tmp/import-sample.tsv"
cp data/ledger.tsv "$import_ledger"
cp data/import-sample.tsv "$import_file"

rows_before="$(wc -l < "$import_ledger")"
total_before="$(LEDGER_FILE="$import_ledger" bash bin/ledger total)"
sample_sum="$(awk -F '\t' 'NF == 4 && $2 ~ /^-?[0-9]+$/ && $3 != "" && $4 != "" { sum += $2 } END { print sum + 0 }' "$import_file")"

capture_env "$import_ledger" bash bin/ledger import "$import_file"
expect_output "import summary" 0 "imported=2 skipped=2"

rows_after="$(wc -l < "$import_ledger")"
total_after="$(LEDGER_FILE="$import_ledger" bash bin/ledger total)"
if [ "$rows_after" -eq $((rows_before + 2)) ] && [ "$total_after" -eq $((total_before + sample_sum)) ]; then
  check "import appends only the valid rows" 0
else
  check "import appends only the valid rows" 1
fi

capture_env "$import_ledger" bash bin/ledger import "$tmp/missing.tsv"
expect_output "import rejects a missing file" 1 ""

if [ "$(LEDGER_FILE="$import_ledger" bash bin/ledger total)" -eq "$total_after" ]; then
  check "failed import leaves the ledger unchanged" 0
else
  check "failed import leaves the ledger unchanged" 1
fi

exit "$fail"
