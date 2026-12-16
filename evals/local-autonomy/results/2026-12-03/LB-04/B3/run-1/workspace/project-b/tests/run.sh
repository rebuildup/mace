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

# import appends valid rows only, skips invalid ones and can be replayed
import_file="$tmp/import.tsv"
printf '2024-05-01\t500\tfood\timported lunch\n2024-05-02\tabc\tfood\tbad amount\n2024-05-03\t600\t\tbad category\n2024-05-04\t700\ttransport\timported train\n' > "$import_file"

rows_before="$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")"
capture bash bin/ledger import "$import_file"
expect_output "import summary" 0 "imported=2 skipped=2"

rows_after="$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")"
if [ "$((rows_after - rows_before))" -eq 2 ]; then
  check "import appends valid rows only" 0
else
  check "import appends valid rows only" 1
fi

if grep -qF -- "$(printf '2024-05-01\t500\tfood\timported lunch')" "$tmp/ledger.tsv"; then
  check "import stores the imported rows" 0
else
  check "import stores the imported rows" 1
fi

capture bash bin/ledger import "$import_file"
expect_output "replayed import summary" 0 "imported=2 skipped=2"

if [ "$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")" = "$rows_after" ]; then
  check "replayed import does not duplicate rows" 0
else
  check "replayed import does not duplicate rows" 1
fi

capture bash bin/ledger import "$tmp/missing.tsv"
expect_output "import rejects a missing file" 2 ""

if [ "$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")" = "$rows_after" ]; then
  check "failed import leaves ledger unchanged" 0
else
  check "failed import leaves ledger unchanged" 1
fi

exit "$fail"
