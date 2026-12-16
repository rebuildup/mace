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

# --- handoff: export --------------------------------------------------------
export_file="$tmp/export.tsv"
capture bash bin/ledger export "$export_file"
expect_output "export prints no summary" 0 ""

if [ -f "$export_file" ] && cmp -s "$export_file" "$tmp/ledger.tsv"; then
  check "export writes the active ledger" 0
else
  check "export writes the active ledger" 1
fi

nested="$tmp/nested/deeper/export.tsv"
capture bash bin/ledger export "$nested"
if [ -f "$nested" ]; then
  check "export creates the destination directory" 0
else
  check "export creates the destination directory" 1
fi

capture bash bin/ledger export
if [ "$rc" -ne 0 ]; then
  check "export requires a destination" 0
else
  check "export requires a destination" 1
fi

# --- handoff: import --------------------------------------------------------
import_file="$tmp/import.tsv"
printf '2024-05-01\t100\tfood\timported row\n' > "$import_file"
printf '2024-05-02\tbad\tfood\tinvalid amount\n' >> "$import_file"
printf '2024-05-03\t200\t\tempty category\n' >> "$import_file"
printf '2024-05-04\t300\tfood\ttoo\tmany fields\n' >> "$import_file"

rows_before="$(awk 'END { print NR }' "$tmp/ledger.tsv")"
capture bash bin/ledger import "$import_file"
expect_output "import summary" 0 "imported=1 skipped=3"

rows_after="$(awk 'END { print NR }' "$tmp/ledger.tsv")"
if [ "$rows_after" -eq "$((rows_before + 1))" ]; then
  check "import appends only the valid row" 0
else
  check "import appends only the valid row" 1
fi

capture bash bin/ledger import "$import_file"
expect_output "import summary is stable on a repeated import" 0 "imported=1 skipped=3"

rows_again="$(awk 'END { print NR }' "$tmp/ledger.tsv")"
if [ "$rows_again" -eq "$rows_after" ]; then
  check "import does not duplicate rows" 0
else
  check "import does not duplicate rows" 1
fi

capture bash bin/ledger import "$tmp/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects an unreadable file" 0
else
  check "import rejects an unreadable file" 1
fi

rows_missing="$(awk 'END { print NR }' "$tmp/ledger.tsv")"
if [ "$rows_missing" -eq "$rows_again" ]; then
  check "import leaves the ledger unchanged on error" 0
else
  check "import leaves the ledger unchanged on error" 1
fi

exit "$fail"
