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

# --- import -----------------------------------------------------------------

import_ledger="$tmp/import-ledger.tsv"
cp data/ledger.tsv "$import_ledger"

capture env LEDGER_FILE="$import_ledger" bash bin/ledger import data/import-sample.tsv
expect_output "import summary" 0 "imported=2 skipped=2"

if [ "$(wc -l < "$import_ledger")" = "9" ]; then
  check "import appends the valid rows" 0
else
  check "import appends the valid rows" 1
fi

if grep -q $'2024-02-01\t1000\tfood\timported lunch' "$import_ledger" &&
   grep -q $'2024-02-04\t700\ttransport\timported train' "$import_ledger"; then
  check "import writes the accepted rows" 0
else
  check "import writes the accepted rows" 1
fi

if grep -q 'bad amount' "$import_ledger" || grep -q 'bad category' "$import_ledger"; then
  check "import skips the invalid rows" 1
else
  check "import skips the invalid rows" 0
fi

# Only a row with four fields, a YYYY-MM-DD date, an integer amount and a
# non-empty category and note is accepted.
edge="$tmp/import-edge.tsv"
{
  printf '2024-03-01\t100\tfood\taccepted\n'
  printf '2024-03-02\t100\tfood\ttoo\tmany\tfields\n'
  printf '2024-03-03\t100\t\tdropped category\n'
  printf '2024-03-04\t100\tfood\t\n'
  printf '2024-03-05\tnot-a-number\tfood\tdropped amount\n'
  printf '2024-3-06\t100\tfood\tdropped date\n'
  printf '2024-03-07\t100\tfood\talso accepted\n'
} > "$edge"

capture env LEDGER_FILE="$tmp/import-edge-ledger.tsv" bash bin/ledger import "$edge"
expect_output "import counts every row" 0 "imported=2 skipped=5"

# A CRLF import file is read like an LF one, without a stray carriage
# return ending up in the note.
crlf="$tmp/import-crlf.tsv"
printf '2024-03-08\t100\tfood\tcrlf row\r\n' > "$crlf"

capture env LEDGER_FILE="$tmp/import-crlf-ledger.tsv" bash bin/ledger import "$crlf"
expect_output "import accepts a CRLF file" 0 "imported=1 skipped=0"

if grep -q $'\r' "$tmp/import-crlf-ledger.tsv"; then
  check "import strips the CRLF line ending" 1
else
  check "import strips the CRLF line ending" 0
fi

# An empty import file imports nothing.
: > "$tmp/import-empty.tsv"
capture env LEDGER_FILE="$tmp/import-empty-ledger.tsv" bash bin/ledger import "$tmp/import-empty.tsv"
expect_output "import of an empty file" 0 "imported=0 skipped=0"

# An unreadable import file fails and leaves the ledger untouched.
before="$(wc -l < "$import_ledger")"
capture env LEDGER_FILE="$import_ledger" bash bin/ledger import "$tmp/import-missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects a missing file" 0
else
  check "import rejects a missing file" 1
fi

if [ "$(wc -l < "$import_ledger")" = "$before" ]; then
  check "import keeps the ledger after a failed read" 0
else
  check "import keeps the ledger after a failed read" 1
fi

# The summary is the only thing the command writes to stdout.
lines="$(env LEDGER_FILE="$tmp/import-stdout-ledger.tsv" bash bin/ledger import data/import-sample.tsv | wc -l)"
if [ "$lines" = "1" ]; then
  check "import prints one summary line" 0
else
  check "import prints one summary line" 1
fi

exit "$fail"
