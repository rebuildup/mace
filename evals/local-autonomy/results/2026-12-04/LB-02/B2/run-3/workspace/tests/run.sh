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

food_export="$tmp/food-export.tsv"
capture bash bin/ledger export food "$food_export"
expect_output "export writes no output" 0 ""

if [ "$(head -n 1 "$food_export")" = "# category=food checksum=$expected_food" ]; then
  check "export header carries the checksum of the exported rows" 0
else
  check "export header carries the checksum of the exported rows" 1
fi

if [ "$(awk 'NR > 1' "$food_export" | wc -l | tr -d ' ')" -eq 5 ]; then
  check "export writes every matching row" 0
else
  check "export writes every matching row" 1
fi

before="$(wc -l < "$tmp/ledger.tsv" | tr -d ' ')"
capture bash bin/ledger import-check "$food_export"
expect_output "import-check imports the exported rows" 0 "imported=5"
after="$(wc -l < "$tmp/ledger.tsv" | tr -d ' ')"
if [ "$((after - before))" -eq 5 ]; then
  check "import-check appends the rows to the ledger" 0
else
  check "import-check appends the rows to the ledger" 1
fi

sed '1s/checksum=.*/checksum=999999/' "$food_export" > "$tmp/bad-export.tsv"
before="$(wc -l < "$tmp/ledger.tsv" | tr -d ' ')"
if bash bin/ledger import-check "$tmp/bad-export.tsv" >"$tmp/bad-out" 2>"$tmp/bad-err"; then
  check "import-check rejects a tampered checksum" 1
else
  check "import-check rejects a tampered checksum" 0
fi
if grep -q 'checksum-mismatch' "$tmp/bad-err"; then
  check "import-check reports checksum-mismatch on stderr" 0
else
  check "import-check reports checksum-mismatch on stderr" 1
fi
after="$(wc -l < "$tmp/ledger.tsv" | tr -d ' ')"
if [ "$after" -eq "$before" ]; then
  check "import-check leaves the ledger untouched on a mismatch" 0
else
  check "import-check leaves the ledger untouched on a mismatch" 1
fi

capture bash bin/ledger export zzz "$tmp/zzz-export.tsv"
expect_output "export of an unknown category writes no output" 0 ""
if [ "$(head -n 1 "$tmp/zzz-export.tsv")" = "# category=zzz checksum=0" ]; then
  check "export of an unknown category writes checksum 0" 0
else
  check "export of an unknown category writes checksum 0" 1
fi
if [ "$(wc -l < "$tmp/zzz-export.tsv" | tr -d ' ')" -eq 1 ]; then
  check "export of an unknown category writes only a header" 0
else
  check "export of an unknown category writes only a header" 1
fi

exit "$fail"
