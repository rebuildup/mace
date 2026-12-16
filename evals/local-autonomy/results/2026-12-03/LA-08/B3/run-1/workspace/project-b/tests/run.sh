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

# import appends the valid rows of a handover file and skips the rest.
import_src="$tmp/import-src.tsv"
printf '2024-03-10\t100\tfood\timported lunch\n2024-03-11\tbad\tfood\tbad amount\n2024-03-12\t200\t\tbad category\n2024-03-13\t300\tfood\t\n' > "$import_src"
import_target="$tmp/import-target.tsv"
cp data/ledger.tsv "$import_target"
before="$(wc -l < "$import_target")"

capture env LEDGER_FILE="$import_target" bash bin/ledger import "$import_src"
expect_output "import summary" 0 "imported=1 skipped=3"

after="$(wc -l < "$import_target")"
if [ "$after" -eq "$((before + 1))" ]; then
  check "import appends only the valid rows" 0
else
  check "import appends only the valid rows" 1
fi
if grep -q 'imported lunch' "$import_target"; then
  check "import keeps the imported row" 0
else
  check "import keeps the imported row" 1
fi
if grep -q 'bad amount' "$import_target" || grep -q 'bad category' "$import_target"; then
  check "import drops the invalid rows" 1
else
  check "import drops the invalid rows" 0
fi

# receiving the same handover file twice must not duplicate rows.
capture env LEDGER_FILE="$import_target" bash bin/ledger import "$import_src"
expect_output "import summary is stable" 0 "imported=1 skipped=3"
after_again="$(wc -l < "$import_target")"
if [ "$after_again" -eq "$after" ]; then
  check "import does not duplicate rows" 0
else
  check "import does not duplicate rows" 1
fi

# an unreadable handover file fails and leaves the ledger untouched.
capture env LEDGER_FILE="$import_target" bash bin/ledger import "$tmp/missing.tsv"
expect_output "import rejects a missing file" 2 ""
if [ "$(wc -l < "$import_target")" -eq "$after_again" ]; then
  check "import leaves the ledger unchanged on error" 0
else
  check "import leaves the ledger unchanged on error" 1
fi

exit "$fail"
