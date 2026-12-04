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

lines_of() {
  wc -l < "$1" | tr -d ' '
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

# --- export / import-check pipeline ---

food_rows="$(awk -F '\t' '$3 == "food" { n++ } END { print n + 0 }' "$tmp/ledger.tsv")"

export_file="$tmp/food-export.tsv"
capture bash bin/ledger export food "$export_file"
expect_output "export food" 0 "exported=$food_rows"

if [ "$(head -n 1 "$export_file")" = "# category=food checksum=$expected_food" ]; then
  check "export header carries checksum" 0
else
  check "export header carries checksum" 1
fi

if [ "$(awk 'NR > 1' "$export_file" | wc -l | tr -d ' ')" = "$food_rows" ]; then
  check "export writes matching rows" 0
else
  check "export writes matching rows" 1
fi

capture bash bin/ledger export food "$tmp/nested/dir/food.tsv"
if [ -f "$tmp/nested/dir/food.tsv" ]; then
  check "export creates parent directories" 0
else
  check "export creates parent directories" 1
fi

capture bash bin/ledger export zzz "$tmp/zzz.tsv"
expect_output "export unknown category" 0 "exported=0"
if [ "$(head -n 1 "$tmp/zzz.tsv")" = "# category=zzz checksum=0" ] && [ "$(lines_of "$tmp/zzz.tsv")" = "1" ]; then
  check "export unknown category is empty" 0
else
  check "export unknown category is empty" 1
fi

rows_before="$(lines_of "$tmp/ledger.tsv")"
capture bash bin/ledger import-check "$export_file"
expect_output "import-check food" 0 "imported=$food_rows"
rows_after="$(lines_of "$tmp/ledger.tsv")"
if [ "$((rows_after - rows_before))" -eq "$food_rows" ]; then
  check "import-check appends rows" 0
else
  check "import-check appends rows" 1
fi

sed '1s/checksum=.*/checksum=999999/' "$export_file" > "$tmp/tampered.tsv"
if bash bin/ledger import-check "$tmp/tampered.tsv" >"$tmp/import.out" 2>"$tmp/import.err"; then
  check "import-check rejects tampered checksum" 1
else
  check "import-check rejects tampered checksum" 0
fi
if grep -q '^checksum-mismatch$' "$tmp/import.err"; then
  check "import-check reports checksum-mismatch" 0
else
  check "import-check reports checksum-mismatch" 1
fi
if [ "$(lines_of "$tmp/ledger.tsv")" = "$rows_after" ]; then
  check "import-check leaves ledger untouched on mismatch" 0
else
  check "import-check leaves ledger untouched on mismatch" 1
fi

exit "$fail"
