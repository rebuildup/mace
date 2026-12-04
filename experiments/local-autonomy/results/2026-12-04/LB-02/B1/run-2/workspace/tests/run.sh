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

# --- export / import-check -------------------------------------------------

export_ledger="$tmp/export-ledger.tsv"
cp data/ledger.tsv "$export_ledger"

capture env LEDGER_FILE="$export_ledger" bash bin/ledger export food "$tmp/food.tsv"
if [ "$rc" -eq 0 ] && [ -z "$out" ]; then
  check "export food exits 0 and prints nothing" 0
else
  check "export food exits 0 and prints nothing" 1
fi

header="$(head -1 "$tmp/food.tsv" 2>/dev/null)"
if [ "$header" = "# category=food checksum=$expected_food" ]; then
  check "export header carries the checksum" 0
else
  check "export header carries the checksum" 1
fi

if [ "$(wc -l < "$tmp/food.tsv")" = "6" ]; then
  check "export writes header plus 5 food rows" 0
else
  check "export writes header plus 5 food rows" 1
fi

if awk 'NR > 1' "$tmp/food.tsv" | cmp -s - <(awk -F '\t' '$3 == "food"' "$export_ledger"); then
  check "exported rows keep the original fields" 0
else
  check "exported rows keep the original fields" 1
fi

capture env LEDGER_FILE="$export_ledger" bash bin/ledger export zzz "$tmp/zzz.tsv"
header="$(head -1 "$tmp/zzz.tsv" 2>/dev/null)"
if [ "$header" = "# category=zzz checksum=0" ] && [ "$(wc -l < "$tmp/zzz.tsv")" = "1" ]; then
  check "export of an unknown category is a header only" 0
else
  check "export of an unknown category is a header only" 1
fi

capture env LEDGER_FILE="$export_ledger" bash bin/ledger export food "$tmp/nested/deep/food.tsv"
if [ "$rc" -eq 0 ] && [ -f "$tmp/nested/deep/food.tsv" ]; then
  check "export creates missing parent directories" 0
else
  check "export creates missing parent directories" 1
fi

import_ledger="$tmp/import-ledger.tsv"
cp data/ledger.tsv "$import_ledger"
cp "$import_ledger" "$tmp/import-before.tsv"
rows_before="$(wc -l < "$import_ledger")"

capture env LEDGER_FILE="$import_ledger" bash bin/ledger import-check "$tmp/food.tsv"
expect_output "import-check appends the food rows" 0 "imported=5"

rows_after="$(wc -l < "$import_ledger")"
if [ "$((rows_after - rows_before))" -eq 5 ]; then
  check "import-check appends 5 rows to the ledger" 0
else
  check "import-check appends 5 rows to the ledger" 1
fi

if head -c "$(wc -c < "$tmp/import-before.tsv")" "$import_ledger" | cmp -s - "$tmp/import-before.tsv"; then
  check "import-check appends without rewriting existing rows" 0
else
  check "import-check appends without rewriting existing rows" 1
fi

sed '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv" > "$tmp/bad.tsv"
capture env LEDGER_FILE="$import_ledger" bash bin/ledger import-check "$tmp/bad.tsv"
if [ "$rc" -eq 1 ]; then
  check "import-check rejects a tampered checksum" 0
else
  check "import-check rejects a tampered checksum" 1
fi

err="$(env LEDGER_FILE="$import_ledger" bash bin/ledger import-check "$tmp/bad.tsv" 2>&1 >/dev/null)"
if [ "$err" = "checksum-mismatch" ]; then
  check "import-check reports checksum-mismatch on stderr" 0
else
  check "import-check reports checksum-mismatch on stderr" 1
fi

if [ "$(wc -l < "$import_ledger")" = "$rows_after" ]; then
  check "ledger untouched when the checksum does not match" 0
else
  check "ledger untouched when the checksum does not match" 1
fi

exit "$fail"
