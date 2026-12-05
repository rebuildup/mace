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

# --- export / import-check ----------------------------------------------
# Uses its own ledger copy so the transfer tests stay independent of the
# rows added by the tests above.
xdir="$tmp/xfer"
mkdir -p "$xdir"
cp data/ledger.tsv "$xdir/ledger.tsv"
cp data/ledger.tsv "$tmp/ledger.orig.tsv"

xfood_sum="$(awk -F '\t' '$3 == "food" { sum += $2 } END { print sum + 0 }' "$xdir/ledger.tsv")"
xfood_rows="$(awk -F '\t' '$3 == "food" { n++ } END { print n + 0 }' "$xdir/ledger.tsv")"

env LEDGER_FILE="$xdir/ledger.tsv" bash bin/ledger export food "$xdir/food.tsv"
if head -1 "$xdir/food.tsv" | grep -q "^# category=food checksum=$xfood_sum$"; then
  check "export header carries the checksum" 0
else
  check "export header carries the checksum" 1
fi

if [ "$(wc -l < "$xdir/food.tsv")" = "$((xfood_rows + 1))" ]; then
  check "export writes every matching row" 0
else
  check "export writes every matching row" 1
fi

if cmp -s data/ledger.tsv "$xdir/ledger.tsv"; then
  check "export leaves the ledger untouched" 0
else
  check "export leaves the ledger untouched" 1
fi

# unknown category: one header line, checksum 0
env LEDGER_FILE="$xdir/ledger.tsv" bash bin/ledger export zzz "$xdir/zzz.tsv"
if [ "$(wc -l < "$xdir/zzz.tsv")" = "1" ] && head -1 "$xdir/zzz.tsv" | grep -q '^# category=zzz checksum=0$'; then
  check "export of an unknown category is header only" 0
else
  check "export of an unknown category is header only" 1
fi

# exact category match only: "lunch" appears in notes, never as a category
env LEDGER_FILE="$xdir/ledger.tsv" bash bin/ledger export lunch "$xdir/lunch.tsv"
if [ "$(wc -l < "$xdir/lunch.tsv")" = "1" ] && head -1 "$xdir/lunch.tsv" | grep -q '^# category=lunch checksum=0$'; then
  check "export matches the category exactly" 0
else
  check "export matches the category exactly" 1
fi

# missing parent directories are created
env LEDGER_FILE="$xdir/ledger.tsv" bash bin/ledger export food "$xdir/deep/nested/food.tsv"
if [ -f "$xdir/deep/nested/food.tsv" ]; then
  check "export creates missing parent directories" 0
else
  check "export creates missing parent directories" 1
fi

# import-check appends the exported rows
xbefore="$(wc -l < "$xdir/ledger.tsv")"
capture env LEDGER_FILE="$xdir/ledger.tsv" bash bin/ledger import-check "$xdir/food.tsv"
expect_output "import-check reports the imported row count" 0 "imported=$xfood_rows"
if [ "$(wc -l < "$xdir/ledger.tsv")" = "$((xbefore + xfood_rows))" ]; then
  check "import-check appends the rows" 0
else
  check "import-check appends the rows" 1
fi

# a tampered checksum is rejected and leaves the ledger alone
sed '1s/checksum=.*/checksum=999999/' "$xdir/food.tsv" > "$xdir/bad.tsv"
xtbefore="$(wc -l < "$xdir/ledger.tsv")"
xrc=0
xerr="$(env LEDGER_FILE="$xdir/ledger.tsv" bash bin/ledger import-check "$xdir/bad.tsv" 2>&1 >/dev/null)" || xrc=$?
if [ "$xrc" -ne 0 ] && [ "$xerr" = "checksum-mismatch" ]; then
  check "import-check rejects a tampered checksum" 0
else
  check "import-check rejects a tampered checksum" 1
fi
if [ "$(wc -l < "$xdir/ledger.tsv")" = "$xtbefore" ]; then
  check "rejected import leaves the ledger untouched" 0
else
  check "rejected import leaves the ledger untouched" 1
fi

# a file without a header is an error, not an empty import
printf '2024-01-05\t1200\tfood\tlunch\n' > "$xdir/nohdr.tsv"
xrc=0
env LEDGER_FILE="$xdir/ledger.tsv" bash bin/ledger import-check "$xdir/nohdr.tsv" >/dev/null 2>&1 || xrc=$?
if [ "$xrc" -ne 0 ] && [ "$(wc -l < "$xdir/ledger.tsv")" = "$xtbefore" ]; then
  check "import-check rejects a file without a header" 0
else
  check "import-check rejects a file without a header" 1
fi

if cmp -s data/ledger.tsv "$tmp/ledger.orig.tsv"; then
  check "data/ledger.tsv is unchanged" 0
else
  check "data/ledger.tsv is unchanged" 1
fi

exit "$fail"
