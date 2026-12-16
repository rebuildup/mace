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

import_src="$tmp/import.tsv"
printf '%s\t%s\t%s\t%s\n' "2024-04-01" "250" "food" "imported lunch" > "$import_src"
printf '%s\t%s\t%s\t%s\n' "2024-04-02" "abc" "food" "bad amount" >> "$import_src"
printf '%s\t%s\t%s\t%s\n' "2024-04-03" "100" "" "empty category" >> "$import_src"
printf '%s\t%s\t%s\t%s\n' "2024-04-04" "-50" "transport" "negative amount" >> "$import_src"

capture bash bin/ledger import "$import_src"
expect_output "import summary" 0 "imported=2 skipped=2"

if awk -F '\t' '$1 == "2024-04-01" && $2 == "250" && $3 == "food" { found = 1 } END { exit(found ? 0 : 1) }' "$tmp/ledger.tsv"; then
  check "import appends valid rows to the ledger" 0
else
  check "import appends valid rows to the ledger" 1
fi

capture bash bin/ledger import "$tmp/missing.tsv"
if [ "$rc" -ne 0 ] && [ -z "$out" ]; then
  check "import of an unreadable file fails" 0
else
  check "import of an unreadable file fails" 1
fi

exit "$fail"
