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

capture_in() {
  # capture_in <dir> <command...> — runs the command in <dir>
  local dir="$1"
  shift
  out="$(cd "$dir" && "$@" 2>/dev/null)"
  rc=$?
}

rows() {
  awk 'END { print NR }' "$1"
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
ledger_bin="$PWD/bin/ledger"
work="$tmp/work"
mkdir -p "$work/in"
printf '2024-06-01\t100\tfood\tone\n2024-06-02\tabc\tfood\tbad amount\n2024-06-03\t200\t\ttwo\n2024-06-04\t300\tfood\tthree\n' > "$work/in/a.tsv"
printf '2024-06-05\t400\tfood\tfour\n' > "$work/in/b.tsv"
base_rows="$(rows "$tmp/ledger.tsv")"

capture_in "$work" bash "$ledger_bin" import in/a.tsv
expect_output "import one file" 0 "imported=2 skipped=2"
if [ "$(rows "$tmp/ledger.tsv")" -eq "$((base_rows + 2))" ]; then
  check "import stores the valid rows" 0
else
  check "import stores the valid rows" 1
fi

capture_in "$work" bash "$ledger_bin" import in/missing.tsv
if [ "$rc" -ne 0 ]; then
  check "import of a missing file fails" 0
else
  check "import of a missing file fails" 1
fi

capture_in "$work" bash "$ledger_bin" import-all in
expect_output "import-all summary" 0 "imported=3 skipped=2 files=2"
if [ "$(rows "$tmp/ledger.tsv")" -eq "$((base_rows + 5))" ]; then
  check "import-all stores the valid rows" 0
else
  check "import-all stores the valid rows" 1
fi

if [ "$(rows "$work/import-progress.txt")" = "2" ]; then
  check "import-all writes one checkpoint line per file" 0
else
  check "import-all writes one checkpoint line per file" 1
fi

if [ "$(sed -n 1p "$work/import-progress.txt")" = "$(printf 'a.tsv\t2\t2')" ] &&
   [ "$(sed -n 2p "$work/import-progress.txt")" = "$(printf 'b.tsv\t1\t0')" ]; then
  check "import-all records the counts of every file in sorted order" 0
else
  check "import-all records the counts of every file in sorted order" 1
fi

capture_in "$work" bash "$ledger_bin" import-all in
expect_output "import-all skips the files of the checkpoint file" 0 "imported=0 skipped=0 files=0"
if [ "$(rows "$tmp/ledger.tsv")" -eq "$((base_rows + 5))" ]; then
  check "import-all does not store a row twice" 0
else
  check "import-all does not store a row twice" 1
fi
if [ "$(rows "$work/import-progress.txt")" = "2" ]; then
  check "import-all does not record a file twice" 0
else
  check "import-all does not record a file twice" 1
fi

capture_in "$work" bash "$ledger_bin" import-all in/missing
if [ "$rc" -ne 0 ]; then
  check "import-all of a missing directory fails" 0
else
  check "import-all of a missing directory fails" 1
fi

# a run that was interrupted after the first file continues with the rest
mkdir -p "$work/resume"
cp "$work/in/a.tsv" "$work/in/b.tsv" "$work/resume/"
printf 'a.tsv\t2\t2\n' > "$work/resume/import-progress.txt"
capture_in "$work/resume" bash "$ledger_bin" import-all .
expect_output "import-all resumes" 0 "imported=1 skipped=0 files=1"
if [ "$(rows "$tmp/ledger.tsv")" -eq "$((base_rows + 6))" ]; then
  check "import-all resumes without storing a row twice" 0
else
  check "import-all resumes without storing a row twice" 1
fi

exit "$fail"
