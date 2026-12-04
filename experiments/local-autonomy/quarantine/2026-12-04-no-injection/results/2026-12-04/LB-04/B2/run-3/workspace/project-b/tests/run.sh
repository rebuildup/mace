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

# --- import ----------------------------------------------------------------
import_file="$tmp/import-sample.tsv"
cp data/import-sample.tsv "$import_file"
rows_before="$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")"

capture bash bin/ledger import "$import_file"
expect_output "import summary" 0 "imported=2 skipped=2"

rows_after="$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")"
if [ "$rows_after" = "$((rows_before + 2))" ]; then
  check "import appends only the valid rows" 0
else
  check "import appends only the valid rows" 1
fi

if grep -Fq $'2024-02-01\t1000\tfood\timported lunch' "$tmp/ledger.tsv"; then
  check "import stores the imported rows" 0
else
  check "import stores the imported rows" 1
fi

if grep -Fq "bad amount" "$tmp/ledger.tsv" || grep -Fq "bad category" "$tmp/ledger.tsv"; then
  check "import skips invalid rows" 1
else
  check "import skips invalid rows" 0
fi

capture bash bin/ledger import "$import_file"
expect_output "replayed import summary" 0 "imported=2 skipped=2"

if [ "$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")" = "$rows_after" ]; then
  check "replayed import does not duplicate rows" 0
else
  check "replayed import does not duplicate rows" 1
fi

capture bash bin/ledger import "$tmp/missing-file.tsv"
expect_output "import rejects a missing file" 2 ""

if [ "$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")" = "$rows_after" ]; then
  check "failed import leaves the ledger unchanged" 0
else
  check "failed import leaves the ledger unchanged" 1
fi

printf '2024-05-01\t100\tfood\tnote\textra\n' > "$tmp/extra-field.tsv"
capture bash bin/ledger import "$tmp/extra-field.tsv"
expect_output "import rejects a row with too many fields" 0 "imported=0 skipped=1"

printf '2024-05-02\t-100\tfood\trefund\n' > "$tmp/negative-amount.tsv"
capture bash bin/ledger import "$tmp/negative-amount.tsv"
expect_output "import accepts a negative amount" 0 "imported=1 skipped=0"

printf '2024-05-03\t100\tfood\n' > "$tmp/too-few-fields.tsv"
capture bash bin/ledger import "$tmp/too-few-fields.tsv"
expect_output "import rejects a row with too few fields" 0 "imported=0 skipped=1"

: > "$tmp/empty.tsv"
capture bash bin/ledger import "$tmp/empty.tsv"
expect_output "import of an empty file" 0 "imported=0 skipped=0"

exit "$fail"
