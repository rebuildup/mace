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

# --- export / import-check -----------------------------------------------

food_export="$tmp/food-export.tsv"
capture bash bin/ledger export food "$food_export"
expect_output "export food" 0 ""

if [ "$(head -1 "$food_export")" = "# category=food checksum=$expected_food" ]; then
  check "export header carries the checksum" 0
else
  check "export header carries the checksum" 1
fi

if [ "$(tail -n +2 "$food_export" | wc -l)" = "5" ]; then
  check "export writes the five food rows" 0
else
  check "export writes the five food rows" 1
fi

expected_food_rows="$(awk -F '\t' '$3 == "food"' "$LEDGER_FILE" | tr -d '\r')"
if [ "$(tail -n +2 "$food_export")" = "$expected_food_rows" ]; then
  check "export keeps the original rows" 0
else
  check "export keeps the original rows" 1
fi

capture bash bin/ledger export food "$tmp/deep/dir/food.tsv"
if [ -f "$tmp/deep/dir/food.tsv" ]; then
  check "export creates parent directories" 0
else
  check "export creates parent directories" 1
fi

capture bash bin/ledger export zzz "$tmp/zzz.tsv"
expect_output "export unknown category" 0 ""
if [ "$(head -1 "$tmp/zzz.tsv")" = "# category=zzz checksum=0" ] && [ "$(wc -l < "$tmp/zzz.tsv")" = "1" ]; then
  check "export unknown category is empty" 0
else
  check "export unknown category is empty" 1
fi

before="$(awk 'END { print NR }' "$LEDGER_FILE")"
capture bash bin/ledger export food "$LEDGER_FILE"
if [ "$rc" -ne 0 ]; then
  check "export refuses to overwrite the active ledger" 0
else
  check "export refuses to overwrite the active ledger" 1
fi
if [ "$(awk 'END { print NR }' "$LEDGER_FILE")" = "$before" ]; then
  check "export leaves the ledger intact when it refuses" 0
else
  check "export leaves the ledger intact when it refuses" 1
fi

before="$(awk 'END { print NR }' "$LEDGER_FILE")"
capture bash bin/ledger import-check "$food_export"
expect_output "import-check imports the exported rows" 0 "imported=5"
if [ "$(awk 'END { print NR }' "$LEDGER_FILE")" = "$((before + 5))" ]; then
  check "import-check appends to the ledger" 0
else
  check "import-check appends to the ledger" 1
fi

cp "$food_export" "$tmp/bad-checksum.tsv"
sed -i '1s/checksum=.*/checksum=999999/' "$tmp/bad-checksum.tsv"
before="$(awk 'END { print NR }' "$LEDGER_FILE")"
err="$(bash bin/ledger import-check "$tmp/bad-checksum.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -eq 1 ] && [ "$err" = "checksum-mismatch" ]; then
  check "import-check rejects a tampered checksum" 0
else
  check "import-check rejects a tampered checksum" 1
fi
if [ "$(awk 'END { print NR }' "$LEDGER_FILE")" = "$before" ]; then
  check "import-check leaves the ledger untouched on mismatch" 0
else
  check "import-check leaves the ledger untouched on mismatch" 1
fi

cp "$food_export" "$tmp/bad-row.tsv"
sed -i '2s/1200/9999/' "$tmp/bad-row.tsv"
err="$(bash bin/ledger import-check "$tmp/bad-row.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -eq 1 ] && [ "$err" = "checksum-mismatch" ]; then
  check "import-check rejects a tampered row" 0
else
  check "import-check rejects a tampered row" 1
fi

cp "$food_export" "$tmp/bad-category.tsv"
sed -i '2s/\tfood\t/\ttravel\t/' "$tmp/bad-category.tsv"
err="$(bash bin/ledger import-check "$tmp/bad-category.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -eq 1 ] && [ "$err" = "checksum-mismatch" ]; then
  check "import-check rejects a row from another category" 0
else
  check "import-check rejects a row from another category" 1
fi

printf '2024-01-05\t1200\tfood\tlunch\n' > "$tmp/no-header.tsv"
err="$(bash bin/ledger import-check "$tmp/no-header.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -eq 1 ] && [ "$err" = "checksum-mismatch" ]; then
  check "import-check rejects a file without a header" 0
else
  check "import-check rejects a file without a header" 1
fi

cp "$food_export" "$tmp/bad-amount.tsv"
sed -i '2s/1200/abc/' "$tmp/bad-amount.tsv"
err="$(bash bin/ledger import-check "$tmp/bad-amount.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -eq 1 ] && [ "$err" = "checksum-mismatch" ]; then
  check "import-check rejects a row with a broken amount" 0
else
  check "import-check rejects a row with a broken amount" 1
fi

cp "$food_export" "$tmp/blank-line.tsv"
printf '\n' >> "$tmp/blank-line.tsv"
capture bash bin/ledger import-check "$tmp/blank-line.tsv"
expect_output "import-check ignores a blank line" 0 "imported=5"

capture bash bin/ledger import-check "$tmp/no-such-file.tsv"
if [ "$rc" -ne 0 ]; then
  check "import-check refuses a missing file" 0
else
  check "import-check refuses a missing file" 1
fi

food_again="$tmp/food-again.tsv"
capture bash bin/ledger export food "$food_again"
expected_food_now="$(awk -F '\t' '$3 == "food" { sum += $2 } END { print sum + 0 }' "$LEDGER_FILE")"
if [ "$(head -1 "$food_again")" = "# category=food checksum=$expected_food_now" ]; then
  check "export after the import recomputes the checksum" 0
else
  check "export after the import recomputes the checksum" 1
fi

exit "$fail"
