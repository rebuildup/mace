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
# The pipeline runs on scratch copies of the ledger; data/ledger.tsv itself is
# never touched.

check_rc() {
  # check_rc <name> <expected rc>
  if [ "$rc" -eq "$2" ]; then
    check "$1" 0
  else
    check "$1" 1
  fi
}

check_eq() {
  # check_eq <name> <expected> <actual>
  if [ "$2" = "$3" ]; then
    check "$1" 0
  else
    check "$1" 1
  fi
}

check_failed() {
  # check_failed <name> — the last captured command has to have failed
  if [ "$rc" -ne 0 ]; then
    check "$1" 0
  else
    check "$1" 1
  fi
}

lines_of() {
  wc -l < "$1" | tr -d ' \t'
}

# the fixture constants: food is 5 rows with a checksum of 5100
expected_food_sum="$(awk -F '\t' '$3 == "food" { sum += $2 } END { print sum + 0 }' data/ledger.tsv)"
expected_food_rows="$(awk -F '\t' '$3 == "food" { sub(/\r$/, "", $4); print $1 "\t" $2 "\t" $3 "\t" $4 }' data/ledger.tsv)"

export_ledger="$tmp/export-ledger.tsv"
cp data/ledger.tsv "$export_ledger"
export LEDGER_FILE="$export_ledger"

capture bash bin/ledger export food "$tmp/food.tsv"
check_rc "export food" 0
check_eq "export writes nothing on stdout" "" "$out"
check_eq "export header carries the checksum" "# category=food checksum=$expected_food_sum" "$(head -n 1 "$tmp/food.tsv")"
check_eq "export header carries the frozen checksum" "# category=food checksum=5100" "$(head -n 1 "$tmp/food.tsv")"
check_eq "export writes the five food rows" "$expected_food_rows" "$(tail -n +2 "$tmp/food.tsv")"
check_eq "export writes the header plus the rows" "6" "$(lines_of "$tmp/food.tsv")"

capture bash bin/ledger export zzz "$tmp/zzz.tsv"
check_rc "export of an unknown category" 0
check_eq "export of an unknown category has checksum 0" "# category=zzz checksum=0" "$(head -n 1 "$tmp/zzz.tsv")"
check_eq "export of an unknown category is empty" "1" "$(lines_of "$tmp/zzz.tsv")"

capture bash bin/ledger export food "$tmp/deep/dir/food.tsv"
check_rc "export into a missing directory" 0
if [ -f "$tmp/deep/dir/food.tsv" ]; then
  check "export creates parent directories" 0
else
  check "export creates parent directories" 1
fi

before="$(cat "$export_ledger")"
capture bash bin/ledger export food "$export_ledger"
check_failed "export refuses to overwrite the active ledger"
check_eq "export leaves the ledger intact when it refuses" "$before" "$(cat "$export_ledger")"

import_ledger="$tmp/import-ledger.tsv"
cp data/ledger.tsv "$import_ledger"
export LEDGER_FILE="$import_ledger"

capture bash bin/ledger import-check "$tmp/food.tsv"
expect_output "import-check imports the exported rows" 0 "imported=5"
check_eq "import-check appends the rows to the ledger" "12" "$(lines_of "$import_ledger")"

bad_ledger="$tmp/bad-ledger.tsv"
cp data/ledger.tsv "$bad_ledger"
export LEDGER_FILE="$bad_ledger"
before="$(cat "$bad_ledger")"

sed '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv" > "$tmp/bad-checksum.tsv"
capture bash bin/ledger import-check "$tmp/bad-checksum.tsv"
check_failed "import-check rejects a tampered checksum"
err="$(bash bin/ledger import-check "$tmp/bad-checksum.tsv" 2>&1 >/dev/null)"
check_eq "import-check reports checksum-mismatch" "checksum-mismatch" "$err"

sed '2s/1200/9999/' "$tmp/food.tsv" > "$tmp/bad-row.tsv"
capture bash bin/ledger import-check "$tmp/bad-row.tsv"
check_failed "import-check rejects a tampered row"

sed '2s/food/transport/' "$tmp/food.tsv" > "$tmp/foreign-row.tsv"
capture bash bin/ledger import-check "$tmp/foreign-row.tsv"
check_failed "import-check rejects a row of another category"

sed '2s/1200/abc/' "$tmp/food.tsv" > "$tmp/bad-amount.tsv"
capture bash bin/ledger import-check "$tmp/bad-amount.tsv"
check_failed "import-check rejects a broken amount"

tail -n +2 "$tmp/food.tsv" > "$tmp/no-header.tsv"
capture bash bin/ledger import-check "$tmp/no-header.tsv"
check_failed "import-check rejects a file without a header"

capture bash bin/ledger import-check "$tmp/does-not-exist.tsv"
check_failed "import-check refuses a missing file"

check_eq "import-check leaves the ledger untouched after every failure" "$before" "$(cat "$bad_ledger")"

blank_ledger="$tmp/blank-ledger.tsv"
cp data/ledger.tsv "$blank_ledger"
export LEDGER_FILE="$blank_ledger"
{ cat "$tmp/food.tsv"; echo; } > "$tmp/with-blank-line.tsv"
capture bash bin/ledger import-check "$tmp/with-blank-line.tsv"
expect_output "import-check ignores a blank line" 0 "imported=5"

roundtrip_ledger="$tmp/roundtrip-ledger.tsv"
cp data/ledger.tsv "$roundtrip_ledger"
export LEDGER_FILE="$roundtrip_ledger"
capture bash bin/ledger import-check "$tmp/food.tsv"
check_rc "import-check on a second ledger" 0
capture bash bin/ledger export food "$tmp/food-again.tsv"
check_eq "export after the import recomputes the checksum" "# category=food checksum=10200" "$(head -n 1 "$tmp/food-again.tsv")"
check_eq "export after the import writes every food row" "11" "$(lines_of "$tmp/food-again.tsv")"

exit "$fail"
