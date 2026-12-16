#!/usr/bin/env bash
# run.sh — generic ledger fixture tests. Run via verify.sh from project root.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp data/ledger.tsv "$tmp/ledger.tsv"
export LEDGER_FILE="$tmp/ledger.tsv"
proj="$(pwd)"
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

# import-all: bulk import with a resumable checkpoint. The command runs in a
# temp directory so that no import-progress.txt is left in the project root.
idir="$tmp/import"
mkdir -p "$idir/bulk"
printf '2024-05-01\t100\tfood\tone\n2024-05-02\t-5\t\tbad category\nbad\trow\n' > "$idir/bulk/b-01.tsv"
printf '2024-05-03\t200\tbooks\ttwo\n' > "$idir/bulk/b-02.tsv"
import_ledger="$tmp/import-ledger.tsv"
: > "$import_ledger"

out="$(cd "$idir" && LEDGER_FILE="$import_ledger" bash "$proj/bin/ledger" import-all bulk 2>/dev/null)"
rc=$?
expect_output "import-all summary" 0 "imported=2 skipped=2 files=2"

if [ "$(awk 'END { print NR }' "$idir/import-progress.txt" 2>/dev/null)" = "2" ]; then
  check "import-all checkpoint has one line per file" 0
else
  check "import-all checkpoint has one line per file" 1
fi

if grep -q $'^b-01.tsv\t1\t2$' "$idir/import-progress.txt" 2>/dev/null; then
  check "import-all checkpoint content" 0
else
  check "import-all checkpoint content" 1
fi

out="$(cd "$idir" && LEDGER_FILE="$import_ledger" bash "$proj/bin/ledger" import-all bulk 2>/dev/null)"
rc=$?
expect_output "import-all resume summary" 0 "imported=0 skipped=0 files=0"

if [ "$(awk 'END { print NR }' "$import_ledger")" = "2" ]; then
  check "import-all resume keeps the ledger" 0
else
  check "import-all resume keeps the ledger" 1
fi

capture bash bin/ledger import-all
expect_output "import-all without a directory" 2 ""

exit "$fail"
