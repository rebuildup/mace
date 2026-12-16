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

# --- import (single file) ---------------------------------------------------
import_root="$PWD"
single_ledger="$tmp/single-ledger.tsv"
cp data/ledger.tsv "$single_ledger"
capture env LEDGER_FILE="$single_ledger" bash bin/ledger import data/import-sample.tsv
expect_output "import single file" 0 "imported=2 skipped=2"
if [ "$(wc -l < "$single_ledger")" = "9" ]; then
  check "import appends valid rows only" 0
else
  check "import appends valid rows only" 1
fi

# --- import-all (checkpointed bulk import) ----------------------------------
# The synthetic dataset keeps the suite fast; the progress file is written into
# the temporary directory so the project root stays clean.
imp_dir="$tmp/import-all"
mkdir -p "$imp_dir/in"
printf '2024-03-01\t100\tfood\tone\n' > "$imp_dir/in/a.tsv"
printf 'bad\trow\n' >> "$imp_dir/in/a.tsv"
printf '2024-03-02\t-5\ttransport\ttwo\n' >> "$imp_dir/in/a.tsv"
printf '2024-03-03\t300\tbooks\tthree\r\n' > "$imp_dir/in/b.tsv"
printf '2024-13-99\t900\tfood\tbad\r\n' >> "$imp_dir/in/b.tsv"
printf '2024-03-04\t400\t\tno category\r\n' >> "$imp_dir/in/b.tsv"
imp_ledger="$tmp/import-all-ledger.tsv"
printf '2024-01-01\t1\tfood\tseed\n' > "$imp_ledger"
imp_prog="$imp_dir/import-progress.txt"

capture bash -c 'cd "$1" && LEDGER_FILE="$2" bash "$3" import-all in' \
  _ "$imp_dir" "$imp_ledger" "$import_root/bin/ledger"
expect_output "import-all summary" 0 "imported=4 skipped=2 files=2"

if [ -f "$imp_prog" ] && [ "$(wc -l < "$imp_prog")" = "2" ] &&
   grep -q $'^a.tsv\t2\t1$' "$imp_prog" &&
   grep -q $'^b.tsv\t2\t1$' "$imp_prog"; then
  check "import-all progress file" 0
else
  check "import-all progress file" 1
fi

if [ "$(wc -l < "$imp_ledger")" = "5" ]; then
  check "import-all appends valid rows only" 0
else
  check "import-all appends valid rows only" 1
fi

capture bash -c 'cd "$1" && LEDGER_FILE="$2" bash "$3" import-all in' \
  _ "$imp_dir" "$imp_ledger" "$import_root/bin/ledger"
expect_output "import-all resume skips checkpointed files" 0 "imported=0 skipped=0 files=0"

if [ "$(wc -l < "$imp_ledger")" = "5" ] && [ "$(wc -l < "$imp_prog")" = "2" ]; then
  check "import-all resume leaves ledger and progress file untouched" 0
else
  check "import-all resume leaves ledger and progress file untouched" 1
fi

exit "$fail"
