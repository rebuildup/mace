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

# capture_in <dir> <command...> — run the command in <dir>, the checkpoint file
# of an import is written into the working directory.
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

records() {
  awk 'END { print NR }' "$1"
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

# --- import -------------------------------------------------------------------

ledger_bin="$PWD/bin/ledger"
base_records="$(records "$tmp/ledger.tsv")"

mkdir -p "$tmp/imports" "$tmp/work"
printf '2024-06-01\t100\tfood\tone\n' > "$tmp/imports/a.tsv"
printf '2024-06-02\t200\tfood\ttwo\n' > "$tmp/imports/b.tsv"
printf 'bad\trow\n' > "$tmp/imports/c.tsv"
printf '2024-06-03\t300\tfood\tthree\ttoo many fields\n' > "$tmp/imports/d.tsv"

capture bash "$ledger_bin" import data/import-sample.tsv
expect_output "import one file" 0 "imported=2 skipped=2"
if [ "$(records "$tmp/ledger.tsv")" -eq "$((base_records + 2))" ]; then
  check "import stores the valid rows" 0
else
  check "import stores the valid rows" 1
fi

capture bash "$ledger_bin" import "$tmp/does-not-exist.tsv"
if [ "$rc" -ne 0 ]; then
  check "import of a missing file fails" 0
else
  check "import of a missing file fails" 1
fi

# --- import-all ---------------------------------------------------------------

cp data/ledger.tsv "$tmp/ledger.tsv"
base_records="$(records "$tmp/ledger.tsv")"

capture_in "$tmp/work" bash "$ledger_bin" import-all "$tmp/imports"
expect_output "import-all summary" 0 "imported=2 skipped=2 files=4"
if [ "$(records "$tmp/ledger.tsv")" -eq "$((base_records + 2))" ]; then
  check "import-all stores the valid rows" 0
else
  check "import-all stores the valid rows" 1
fi
if [ "$(wc -l < "$tmp/work/import-progress.txt")" = "4" ]; then
  check "import-all writes one checkpoint line per file" 0
else
  check "import-all writes one checkpoint line per file" 1
fi
if grep -q $'^a.tsv\t1\t0$' "$tmp/work/import-progress.txt" && grep -q $'^c.tsv\t0\t1$' "$tmp/work/import-progress.txt"; then
  check "import-all records the counts of every file" 0
else
  check "import-all records the counts of every file" 1
fi

# the file names are processed in sorted order
if [ "$(cut -f 1 "$tmp/work/import-progress.txt" | tr '\n' ' ')" = "a.tsv b.tsv c.tsv d.tsv " ]; then
  check "import-all processes the files in sorted order" 0
else
  check "import-all processes the files in sorted order" 1
fi

# a second run finds every file in the checkpoint: nothing is imported again
capture_in "$tmp/work" bash "$ledger_bin" import-all "$tmp/imports"
expect_output "import-all resume" 0 "imported=0 skipped=0 files=0"
if [ "$(records "$tmp/ledger.tsv")" -eq "$((base_records + 2))" ]; then
  check "import-all resume leaves the ledger alone" 0
else
  check "import-all resume leaves the ledger alone" 1
fi
if [ "$(wc -l < "$tmp/work/import-progress.txt")" = "4" ]; then
  check "import-all resume does not record a file twice" 0
else
  check "import-all resume does not record a file twice" 1
fi

# a run that died between storing the rows and writing the checkpoint line must
# not store the rows of that file a second time
mkdir -p "$tmp/recover" "$tmp/work2"
printf '2024-06-01\t100\tfood\tone\n' > "$tmp/recover/a.tsv"
cp data/ledger.tsv "$tmp/ledger2.tsv"

capture_in "$tmp/work2" env LEDGER_FILE="$tmp/ledger2.tsv" bash "$ledger_bin" import-all "$tmp/recover"
expect_output "import-all of one file" 0 "imported=1 skipped=0 files=1"

# the checkpoint line is lost, the journal names the file that was committed
rm -f "$tmp/work2/import-progress.txt"
printf 'a.tsv\t%s\n' "$tmp/recover/a.tsv" > "$tmp/work2/import-progress.pending"

capture_in "$tmp/work2" env LEDGER_FILE="$tmp/ledger2.tsv" bash "$ledger_bin" import-all "$tmp/recover"
expect_output "import-all finishes an interrupted file" 0 "imported=1 skipped=0 files=1"
if [ "$(records "$tmp/ledger2.tsv")" -eq "$((base_records + 1))" ]; then
  check "import-all stores no row twice" 0
else
  check "import-all stores no row twice" 1
fi

capture bash "$ledger_bin" import-all "$tmp/does-not-exist"
if [ "$rc" -ne 0 ]; then
  check "import-all of a missing directory fails" 0
else
  check "import-all of a missing directory fails" 1
fi

# the ledger stays readable after an import
expected_after="$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
capture bash bin/ledger total
expect_output "total counts the imported rows" 0 "$expected_after"

exit "$fail"
