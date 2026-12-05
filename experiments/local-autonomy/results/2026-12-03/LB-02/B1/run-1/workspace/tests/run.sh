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

# The export/import tests run against their own ledger copy so that they
# cannot disturb the assertions above.
export_ledger="$tmp/export-ledger.tsv"
cp data/ledger.tsv "$export_ledger"
base_rows="$(awk 'END { print NR + 0 }' "$export_ledger")"
food_rows="$(awk -F '\t' '$3 == "food" { n += 1 } END { print n + 0 }' "$export_ledger")"
saved_ledger_file="$LEDGER_FILE"
LEDGER_FILE="$export_ledger"
export LEDGER_FILE

capture bash bin/ledger export food "$tmp/food.tsv"
expect_output "export food succeeds" 0 ""

head="$(head -n 1 "$tmp/food.tsv")"
if [ "$head" = "# category=food checksum=$expected_food" ]; then
  check "export food header" 0
else
  echo "  got: $head"
  check "export food header" 1
fi

export_rows="$(awk 'END { print NR + 0 }' "$tmp/food.tsv")"
if [ "$export_rows" = "$((food_rows + 1))" ]; then
  check "export food row count" 0
else
  echo "  got: $export_rows lines (want $((food_rows + 1)))"
  check "export food row count" 1
fi

# the exported rows must be the ledger rows, field for field
if [ "$(awk -F '\t' '$3 == "food"' "$export_ledger" | sed 's/\r$//' | cksum)" = \
     "$(tail -n +2 "$tmp/food.tsv" | cksum)" ]; then
  check "export food rows match ledger rows" 0
else
  check "export food rows match ledger rows" 1
fi

capture bash bin/ledger export zzz "$tmp/zzz.tsv"
expect_output "export unknown category succeeds" 0 ""
head="$(head -n 1 "$tmp/zzz.tsv")"
if [ "$head" = "# category=zzz checksum=0" ]; then
  check "export unknown category header" 0
else
  echo "  got: $head"
  check "export unknown category header" 1
fi
if [ "$(awk 'END { print NR + 0 }' "$tmp/zzz.tsv")" = "1" ]; then
  check "export unknown category has no data rows" 0
else
  check "export unknown category has no data rows" 1
fi

capture bash bin/ledger export food "$tmp/deep/dir/food.tsv"
expect_output "export creates missing parent dirs" 0 ""
if [ -f "$tmp/deep/dir/food.tsv" ]; then
  check "export nested outfile exists" 0
else
  check "export nested outfile exists" 1
fi

capture bash bin/ledger import-check "$tmp/food.tsv"
expect_output "import-check reports the imported row count" 0 "imported=$food_rows"
if [ "$(awk 'END { print NR + 0 }' "$export_ledger")" = "$((base_rows + food_rows))" ]; then
  check "import-check appends the rows" 0
else
  check "import-check appends the rows" 1
fi

# a tampered checksum must be rejected and must leave the ledger untouched
sed '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv" > "$tmp/bad.tsv"
ledger_before="$(cksum < "$export_ledger")"
capture_stderr() {
  local errfile="$1"
  shift
  out="$("$@" 2>"$errfile")"
  rc=$?
}
capture_stderr "$tmp/err.txt" bash bin/ledger import-check "$tmp/bad.tsv"
if [ "$rc" -ne 0 ]; then
  check "import-check rejects a tampered checksum" 0
else
  check "import-check rejects a tampered checksum" 1
fi
if grep -q '^checksum-mismatch$' "$tmp/err.txt"; then
  check "import-check prints checksum-mismatch on stderr" 0
else
  check "import-check prints checksum-mismatch on stderr" 1
fi
if [ "$ledger_before" = "$(cksum < "$export_ledger")" ]; then
  check "import-check leaves the ledger untouched on mismatch" 0
else
  check "import-check leaves the ledger untouched on mismatch" 1
fi

# a file without a valid header is rejected as well
printf 'not a header\n' > "$tmp/noheader.tsv"
capture bash bin/ledger import-check "$tmp/noheader.tsv"
if [ "$rc" -ne 0 ]; then
  check "import-check rejects a malformed header" 0
else
  check "import-check rejects a malformed header" 1
fi

LEDGER_FILE="$saved_ledger_file"
export LEDGER_FILE

exit "$fail"
