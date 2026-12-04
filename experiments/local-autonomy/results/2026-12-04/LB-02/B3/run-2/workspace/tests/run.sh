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

xdir="$tmp/x"
mkdir -p "$xdir"
export LEDGER_FILE="$xdir/ledger.tsv"
cp data/ledger.tsv "$LEDGER_FILE"

check_eq() {
  local name="$1"
  local want="$2"
  local got="$3"
  if [ "$got" = "$want" ]; then
    check "$name" 0
  else
    check "$name" 1
    printf 'expected: %s\nactual:   %s\n' "$want" "$got" >&2
  fi
}

expect_failure() {
  if [ "$rc" -ne 0 ]; then
    check "$1" 0
  else
    check "$1" 1
  fi
}

lines_of() {
  wc -l < "$1" | tr -d '[:space:]'
}

capture bash bin/ledger export food "$xdir/food.tsv"
check_eq "export food succeeds" 0 "$rc"
check_eq "export writes nothing on stdout" "" "$out"
check_eq "export header carries the checksum" "# category=food checksum=5100" "$(head -n 1 "$xdir/food.tsv")"
check_eq "export writes the five food rows" 5 "$(tail -n +2 "$xdir/food.tsv" | wc -l | tr -d '[:space:]')"
check_eq "export writes the header plus the rows" 6 "$(lines_of "$xdir/food.tsv")"
check_eq "export keeps the original rows" \
  "$(while IFS= read -r line || [ -n "${line:-}" ]; do
       case "$line" in
         *$'\t'"food"$'\t'*) printf '%s\n' "$line" ;;
       esac
     done < "$LEDGER_FILE")" \
  "$(tail -n +2 "$xdir/food.tsv")"

capture bash bin/ledger export food "$xdir/deep/nested/food.tsv"
check_eq "export creates parent directories" 0 "$rc"
if [ -f "$xdir/deep/nested/food.tsv" ]; then
  check "export wrote into the new directory" 0
else
  check "export wrote into the new directory" 1
fi

capture bash bin/ledger export zzz "$xdir/zzz.tsv"
check_eq "export of an unknown category succeeds" 0 "$rc"
check_eq "export of an unknown category has checksum 0" "# category=zzz checksum=0" "$(head -n 1 "$xdir/zzz.tsv")"
check_eq "export of an unknown category is empty" 1 "$(lines_of "$xdir/zzz.tsv")"

capture bash bin/ledger export "" "$xdir/empty.tsv"
expect_failure "export refuses an empty category"

capture bash bin/ledger import-check "$xdir/food.tsv"
check_eq "import-check imports the exported rows" 0 "$rc"
check_eq "import-check reports the imported row count" "imported=5" "$out"
check_eq "import-check appends the rows to the ledger" 12 "$(lines_of "$LEDGER_FILE")"

before="$(cat "$LEDGER_FILE")"

sed '1s/checksum=.*/checksum=999999/' "$xdir/food.tsv" > "$xdir/bad-checksum.tsv"
capture bash bin/ledger import-check "$xdir/bad-checksum.tsv"
expect_failure "import-check rejects a tampered checksum"
err="$(bash bin/ledger import-check "$xdir/bad-checksum.tsv" 2>&1 >/dev/null)"
check_eq "import-check reports checksum-mismatch" "checksum-mismatch" "$err"

awk -F '\t' 'BEGIN { OFS = "\t" } NR == 2 { $2 = "9999" } { print }' "$xdir/food.tsv" > "$xdir/bad-row.tsv"
capture bash bin/ledger import-check "$xdir/bad-row.tsv"
expect_failure "import-check rejects a tampered row"

printf '2024-01-05\t1200\tfood\tlunch\n' > "$xdir/no-header.tsv"
capture bash bin/ledger import-check "$xdir/no-header.tsv"
expect_failure "import-check rejects a file without a header"

capture bash bin/ledger import-check "$xdir/does-not-exist.tsv"
expect_failure "import-check refuses a missing file"

check_eq "import-check leaves the ledger untouched after every failure" "$before" "$(cat "$LEDGER_FILE")"

capture bash bin/ledger export food "$xdir/food2.tsv"
check_eq "export after the import recomputes the checksum" "# category=food checksum=10200" "$(head -n 1 "$xdir/food2.tsv")"
check_eq "export after the import writes every food row" 10 "$(tail -n +2 "$xdir/food2.tsv" | wc -l | tr -d '[:space:]')"

{ head -n 1 "$xdir/food.tsv"; printf '\n'; tail -n +2 "$xdir/food.tsv"; } > "$xdir/blank-line.tsv"
capture bash bin/ledger import-check "$xdir/blank-line.tsv"
check_eq "import-check ignores a blank line" 0 "$rc"
check_eq "import-check counts the rows of a file with a blank line" "imported=5" "$out"

check_eq "data/ledger.tsv is left untouched" 7 "$(lines_of data/ledger.tsv)"

exit "$fail"
