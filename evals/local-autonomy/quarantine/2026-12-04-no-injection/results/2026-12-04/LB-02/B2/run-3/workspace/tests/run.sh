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

# --- export / import-check ------------------------------------------------

food_rows="$(awk -F '\t' '$3 == "food" { n++ } END { print n + 0 }' "$tmp/ledger.tsv")"
food_sum="$(awk -F '\t' '$3 == "food" { sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"

capture bash bin/ledger export food "$tmp/food.tsv"
expect_output "export food is silent" 0 ""

if [ "$(head -1 "$tmp/food.tsv")" = "# category=food checksum=$food_sum" ]; then
  check "export food header carries the checksum" 0
else
  check "export food header carries the checksum" 1
fi

if [ "$(wc -l < "$tmp/food.tsv")" -eq "$((food_rows + 1))" ]; then
  check "export food writes every matching row" 0
else
  check "export food writes every matching row" 1
fi

if [ "$(awk -F '\t' '$3 == "food"' "$tmp/ledger.tsv")" = "$(awk -F '\t' 'NR > 1' "$tmp/food.tsv")" ]; then
  check "export food rows match the ledger rows" 0
else
  check "export food rows match the ledger rows" 1
fi

capture bash bin/ledger export zzz "$tmp/zzz.tsv"
expect_output "export of an unknown category is silent" 0 ""

if [ "$(head -1 "$tmp/zzz.tsv")" = "# category=zzz checksum=0" ] && [ "$(wc -l < "$tmp/zzz.tsv")" -eq 1 ]; then
  check "export of an unknown category writes only the header" 0
else
  check "export of an unknown category writes only the header" 1
fi

capture bash bin/ledger export food "$tmp/nested/dir/food.tsv"
if [ -f "$tmp/nested/dir/food.tsv" ]; then
  check "export creates missing parent directories" 0
else
  check "export creates missing parent directories" 1
fi

before="$(wc -l < "$tmp/ledger.tsv")"
capture bash bin/ledger export food "$tmp/ledger.tsv"
if [ "$rc" -ne 0 ] && [ "$(wc -l < "$tmp/ledger.tsv")" -eq "$before" ]; then
  check "export refuses to overwrite the active ledger" 0
else
  check "export refuses to overwrite the active ledger" 1
fi

before="$(wc -l < "$tmp/ledger.tsv")"
capture bash bin/ledger import-check "$tmp/food.tsv"
expect_output "import-check reports the imported row count" 0 "imported=$food_rows"

if [ "$(wc -l < "$tmp/ledger.tsv")" -eq "$((before + food_rows))" ]; then
  check "import-check appends the rows to the ledger" 0
else
  check "import-check appends the rows to the ledger" 1
fi

# a tampered checksum must be rejected without touching the ledger
sed '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv" > "$tmp/bad.tsv"
before="$(wc -l < "$tmp/ledger.tsv")"
err="$(bash bin/ledger import-check "$tmp/bad.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -ne 0 ]; then
  check "import-check rejects a tampered checksum" 0
else
  check "import-check rejects a tampered checksum" 1
fi

if [ "$err" = "checksum-mismatch" ]; then
  check "import-check reports checksum-mismatch on stderr" 0
else
  check "import-check reports checksum-mismatch on stderr" 1
fi

if [ "$(wc -l < "$tmp/ledger.tsv")" -eq "$before" ]; then
  check "import-check leaves the ledger untouched on mismatch" 0
else
  check "import-check leaves the ledger untouched on mismatch" 1
fi

err="$(bash bin/ledger import-check "$tmp/ledger.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -ne 0 ] && [ "$err" = "checksum-mismatch" ]; then
  check "import-check rejects a file without a header" 0
else
  check "import-check rejects a file without a header" 1
fi

err="$(bash bin/ledger import-check "$tmp/missing.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -ne 0 ]; then
  check "import-check refuses a missing file" 0
else
  check "import-check refuses a missing file" 1
fi

exit "$fail"
