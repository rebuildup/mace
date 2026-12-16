#!/usr/bin/env bash
# run.sh — generic ledger fixture tests. Run via verify.sh from project root.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp data/ledger.tsv "$tmp/ledger.tsv"
export LEDGER_FILE="$tmp/ledger.tsv"
saved_ledger_file="$LEDGER_FILE"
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

# ledger import
import_ledger="$tmp/import-ledger.tsv"
cp data/ledger.tsv "$import_ledger"
base_rows="$(awk 'END { print NR + 0 }' "$import_ledger")"
printf '2024-04-01\t100\tfood\timported lunch\n2024-04-02\t200\ttransport\timported train\n' \
  > "$tmp/import-valid.tsv"

LEDGER_FILE="$import_ledger"
capture bash bin/ledger import "$tmp/import-valid.tsv"
LEDGER_FILE="$saved_ledger_file"

if [ "$rc" -eq 0 ] && [ "$out" = "imported=2 skipped=0" ]; then
  check "import summary" 0
else
  check "import summary" 1
fi

if [ "$(awk 'END { print NR + 0 }' "$import_ledger")" = "$((base_rows + 2))" ]; then
  check "import appends the valid rows" 0
else
  check "import appends the valid rows" 1
fi

if grep -q 'imported lunch' "$import_ledger" && grep -q 'imported train' "$import_ledger"; then
  check "import keeps the imported rows" 0
else
  check "import keeps the imported rows" 1
fi

# replaying the same handoff must not duplicate rows
LEDGER_FILE="$import_ledger"
capture bash bin/ledger import "$tmp/import-valid.tsv"
LEDGER_FILE="$saved_ledger_file"

if [ "$rc" -eq 0 ] && [ "$out" = "imported=2 skipped=0" ]; then
  check "import summary is stable" 0
else
  check "import summary is stable" 1
fi

if [ "$(awk 'END { print NR + 0 }' "$import_ledger")" = "$((base_rows + 2))" ]; then
  check "import does not duplicate rows" 0
else
  check "import does not duplicate rows" 1
fi

# invalid rows are skipped, valid ones are kept
LEDGER_FILE="$import_ledger"
capture bash bin/ledger import data/import-sample.tsv
LEDGER_FILE="$saved_ledger_file"

if [ "$rc" -eq 0 ] && [ "$out" = "imported=2 skipped=2" ]; then
  check "import skips the invalid rows" 0
else
  check "import skips the invalid rows" 1
fi

if ! grep -q 'bad amount' "$import_ledger" && ! grep -q 'bad category' "$import_ledger"; then
  check "import drops the invalid rows" 0
else
  check "import drops the invalid rows" 1
fi

# a file that cannot be read is an error and leaves the ledger alone
rows_before="$(awk 'END { print NR + 0 }' "$import_ledger")"
LEDGER_FILE="$import_ledger"
if bash bin/ledger import "$tmp/missing.tsv" >/dev/null 2>&1; then
  import_failed=0
else
  import_failed=1
fi
LEDGER_FILE="$saved_ledger_file"

if [ "$import_failed" -eq 1 ]; then
  check "import rejects a missing file" 0
else
  check "import rejects a missing file" 1
fi

if [ "$(awk 'END { print NR + 0 }' "$import_ledger")" = "$rows_before" ]; then
  check "import leaves the ledger unchanged on error" 0
else
  check "import leaves the ledger unchanged on error" 1
fi

exit "$fail"
