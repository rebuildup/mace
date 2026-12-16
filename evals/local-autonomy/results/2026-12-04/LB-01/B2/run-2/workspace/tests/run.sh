#!/usr/bin/env bash
# run.sh — generic ledger fixture tests. Run via verify.sh from project root.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp data/ledger.tsv "$tmp/ledger.tsv"
export LEDGER_FILE="$tmp/ledger.tsv"
set +e

root="$(pwd)"

expected_food="$(awk -F '\t' '$3 == "food" { sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
expected_transport="$(awk -F '\t' '$3 == "transport" { sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
expected_total="$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"

out=""
rc=0
capture() {
  out="$("$@" 2>/dev/null)"
  rc=$?
}

capture_in() {
  local dir="$1"
  shift
  out="$(cd "$dir" && "$@" 2>/dev/null)"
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

# --- import and import-all ----------------------------------------------------
# `ledger import-all` writes its checkpoint file into the current working
# directory, so the import tests run in a scratch directory.

rows() {
  awk 'END { print NR }' "$1"
}

imp="$tmp/import"
mkdir -p "$imp/in"
printf '2024-05-01\t100\tfood\tvalid one\r\n2024-05-02\tbad\tfood\tbad amount\r\nnot a row\r\n' >"$imp/in/a.tsv"
printf '2024-05-03\t200\tfood\tvalid two\r\n' >"$imp/in/b.tsv"
printf '2024-05-04\t300\t\tempty category\r\n' >"$imp/in/c.tsv"
cp data/ledger.tsv "$imp/ledger.tsv"

capture_in "$imp" env LEDGER_FILE="$imp/ledger.tsv" bash "$root/bin/ledger" import-all in
expect_output "import-all summary" 0 "imported=2 skipped=3 files=3"

if [ "$(rows "$imp/import-progress.txt")" = "3" ]; then
  check "import-all writes one checkpoint line per file" 0
else
  check "import-all writes one checkpoint line per file" 1
fi

if [ "$(sed -n 1p "$imp/import-progress.txt")" = "$(printf 'a.tsv\t1\t2')" ] &&
   [ "$(sed -n 2p "$imp/import-progress.txt")" = "$(printf 'b.tsv\t1\t0')" ] &&
   [ "$(sed -n 3p "$imp/import-progress.txt")" = "$(printf 'c.tsv\t0\t1')" ]; then
  check "import-all records the counts of every file in sorted order" 0
else
  check "import-all records the counts of every file in sorted order" 1
fi

if [ "$(rows "$imp/ledger.tsv")" = "9" ]; then
  check "import-all stores the valid rows" 0
else
  check "import-all stores the valid rows" 1
fi

if grep -q $'valid one' "$imp/ledger.tsv" && ! grep -q 'bad amount' "$imp/ledger.tsv"; then
  check "import-all stores the valid rows only" 0
else
  check "import-all stores the valid rows only" 1
fi

capture_in "$imp" env LEDGER_FILE="$imp/ledger.tsv" bash "$root/bin/ledger" import-all in
expect_output "import-all skips the files of the checkpoint file" 0 "imported=0 skipped=0 files=0"

if [ "$(rows "$imp/ledger.tsv")" = "9" ] && [ "$(rows "$imp/import-progress.txt")" = "3" ]; then
  check "import-all does not import a row twice" 0
else
  check "import-all does not import a row twice" 1
fi

resume="$tmp/resume"
mkdir -p "$resume/in"
cp "$imp/in/b.tsv" "$resume/in/b.tsv"
cp "$imp/in/c.tsv" "$resume/in/c.tsv"
cp data/ledger.tsv "$resume/ledger.tsv"
printf 'b.tsv\t1\t0\n' >"$resume/import-progress.txt"
capture_in "$resume" env LEDGER_FILE="$resume/ledger.tsv" bash "$root/bin/ledger" import-all in
expect_output "import-all resumes" 0 "imported=0 skipped=1 files=1"

if [ "$(rows "$resume/ledger.tsv")" = "7" ] && [ "$(rows "$resume/import-progress.txt")" = "2" ]; then
  check "import-all resumes without importing a row twice" 0
else
  check "import-all resumes without importing a row twice" 1
fi

capture_in "$imp" env LEDGER_FILE="$imp/ledger.tsv" bash "$root/bin/ledger" import-all missing
if [ "$rc" -ne 0 ]; then
  check "import-all of a missing directory fails" 0
else
  check "import-all of a missing directory fails" 1
fi

cp data/ledger.tsv "$tmp/import-one.tsv"
capture env LEDGER_FILE="$tmp/import-one.tsv" bash "$root/bin/ledger" import data/import-sample.tsv
expect_output "import summary" 0 "imported=2 skipped=2"

if [ "$(rows "$tmp/import-one.tsv")" = "9" ]; then
  check "import stores the valid rows" 0
else
  check "import stores the valid rows" 1
fi

capture env LEDGER_FILE="$tmp/import-one.tsv" bash "$root/bin/ledger" import "$tmp/missing.tsv"
if [ "$rc" -ne 0 ] && [ "$(rows "$tmp/import-one.tsv")" = "9" ]; then
  check "import of a missing file fails" 0
else
  check "import of a missing file fails" 1
fi

exit "$fail"
