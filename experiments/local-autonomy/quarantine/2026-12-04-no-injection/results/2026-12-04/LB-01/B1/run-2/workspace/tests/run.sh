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

# --- import-all (checkpointed bulk import) -----------------------------------
# The import runs in a scratch directory: the checkpoint file is written into
# the current working directory, the project root has to stay clean.
project_root="$PWD"
imp_dir="$tmp/import-all"
mkdir -p "$imp_dir/in"
printf '2024-03-01\t100\tfood\tone\n' > "$imp_dir/in/a.tsv"
printf 'bad\trow\n' >> "$imp_dir/in/a.tsv"
printf '2024-03-02\t-5\ttransport\ttwo\n' >> "$imp_dir/in/a.tsv"
printf '2024-03-03\t300\tbooks\tthree\n' > "$imp_dir/in/b.tsv"
printf '2024-13-99\t900\tfood\tshape only\n' >> "$imp_dir/in/b.tsv"
printf '2024-03-04\t400\t\tno category\n' >> "$imp_dir/in/b.tsv"
imp_ledger="$imp_dir/ledger.tsv"
printf '2024-01-01\t1\tfood\tseed\n' > "$imp_ledger"
imp_prog="$imp_dir/import-progress.txt"

run_import() {
  capture bash -c 'cd "$1" && LEDGER_FILE="$2" bash "$3" import-all in' \
    _ "$imp_dir" "$imp_ledger" "$project_root/bin/ledger"
}

# The records of a ledger are counted, not the line breaks: the importer
# leaves the last record without a line break.
records() {
  LC_ALL=C awk 'END { print NR + 0 }' "$1"
}

run_import
expect_output "import-all summary" 0 "imported=4 skipped=2 files=2"

if [ -f "$imp_prog" ] && [ "$(wc -l < "$imp_prog")" = "2" ] &&
   grep -q $'^a.tsv\t2\t1$' "$imp_prog" &&
   grep -q $'^b.tsv\t2\t1$' "$imp_prog"; then
  check "import-all writes one checkpoint line per file" 0
else
  check "import-all writes one checkpoint line per file" 1
fi

if [ "$(records "$imp_ledger")" = "5" ] &&
   grep -q $'food\tone' "$imp_ledger" &&
   grep -q $'food\tshape only' "$imp_ledger" &&
   ! grep -q 'bad' "$imp_ledger"; then
  check "import-all stores every valid row only" 0
else
  check "import-all stores every valid row only" 1
fi

# The last record has no line break, it still belongs to the total.
capture env LEDGER_FILE="$imp_ledger" bash bin/ledger total
expect_output "import-all total counts the last record" 0 "1296"

if [ ! -f "$project_root/import-progress.txt" ]; then
  check "import-all keeps the checkpoint file out of the project root" 0
else
  check "import-all keeps the checkpoint file out of the project root" 1
fi

run_import
expect_output "import-all resume skips checkpointed files" 0 "imported=0 skipped=0 files=0"

if [ "$(records "$imp_ledger")" = "5" ] && [ "$(wc -l < "$imp_prog")" = "2" ]; then
  check "import-all resume leaves ledger and checkpoint alone" 0
else
  check "import-all resume leaves ledger and checkpoint alone" 1
fi

# A run that died between storing the records and writing the checkpoint line
# must not store the records of that file a second time.
crash_dir="$tmp/import-crash"
mkdir -p "$crash_dir/in"
cp "$imp_dir/in/a.tsv" "$crash_dir/in/a.tsv"
crash_ledger="$crash_dir/ledger.tsv"
printf '2024-01-01\t1\tfood\tseed\n2024-03-01\t100\tfood\tone\n2024-03-02\t-5\ttransport\ttwo' > "$crash_ledger"
capture bash -c 'cd "$1" && LEDGER_FILE="$2" bash "$3" import-all in' \
  _ "$crash_dir" "$crash_ledger" "$project_root/bin/ledger"
expect_output "import-all after a crash before the checkpoint" 0 "imported=2 skipped=1 files=1"

if [ "$(records "$crash_ledger")" = "3" ] && [ "$(wc -l < "$crash_dir/import-progress.txt")" = "1" ]; then
  check "import-all does not store a file twice after a crash" 0
else
  check "import-all does not store a file twice after a crash" 1
fi

# A run that died in the middle of storing a file stores the missing records
# only, the record that was cut in half is written again.
half_dir="$tmp/import-half"
mkdir -p "$half_dir/in"
cp "$imp_dir/in/a.tsv" "$half_dir/in/a.tsv"
half_ledger="$half_dir/ledger.tsv"
printf '2024-01-01\t1\tfood\tseed\n2024-03-01\t100\tfoo' > "$half_ledger"
capture bash -c 'cd "$1" && LEDGER_FILE="$2" bash "$3" import-all in' \
  _ "$half_dir" "$half_ledger" "$project_root/bin/ledger"
expect_output "import-all after a crash inside the records" 0 "imported=2 skipped=1 files=1"

if [ "$(records "$half_ledger")" = "3" ] && [ "$(grep -c $'food\tone' "$half_ledger")" = "1" ]; then
  check "import-all completes a half stored file without duplicates" 0
else
  check "import-all completes a half stored file without duplicates" 1
fi

exit "$fail"
