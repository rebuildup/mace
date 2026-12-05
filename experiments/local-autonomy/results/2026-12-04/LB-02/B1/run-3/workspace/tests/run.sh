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

# --- export / import-check ---------------------------------------------------
export_out="$(bash bin/ledger export food "$tmp/food.tsv" 2>/dev/null)"
if [ -z "$export_out" ] && [ -f "$tmp/food.tsv" ] \
  && [ "$(head -1 "$tmp/food.tsv")" = "# category=food checksum=$expected_food" ] \
  && [ "$(wc -l < "$tmp/food.tsv")" = "6" ]; then
  check "export food writes header and 5 rows" 0
else
  check "export food writes header and 5 rows" 1
fi

if bash bin/ledger export zzz "$tmp/zzz.tsv" >/dev/null 2>&1 \
  && [ "$(head -1 "$tmp/zzz.tsv")" = "# category=zzz checksum=0" ] \
  && [ "$(wc -l < "$tmp/zzz.tsv")" = "1" ]; then
  check "export unknown category writes checksum 0 and one line" 0
else
  check "export unknown category writes checksum 0 and one line" 1
fi

if bash bin/ledger export food "$tmp/nested/dir/food.tsv" >/dev/null 2>&1 \
  && [ -f "$tmp/nested/dir/food.tsv" ]; then
  check "export creates missing parent directories" 0
else
  check "export creates missing parent directories" 1
fi

ledger_before="$(cat "$LEDGER_FILE")"
sed '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv" > "$tmp/bad.tsv"
err="$(bash bin/ledger import-check "$tmp/bad.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -eq 1 ] && [ "$err" = "checksum-mismatch" ] \
  && [ "$ledger_before" = "$(cat "$LEDGER_FILE")" ]; then
  check "import-check rejects a tampered checksum and keeps the ledger" 0
else
  check "import-check rejects a tampered checksum and keeps the ledger" 1
fi

capture bash bin/ledger import-check "$tmp/food.tsv"
expect_output "import-check imports the exported rows" 0 "imported=5"

exit "$fail"
