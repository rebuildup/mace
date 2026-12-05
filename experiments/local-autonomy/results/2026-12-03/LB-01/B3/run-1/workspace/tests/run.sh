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

# --- ledger import-all ------------------------------------------------------
# The bulk fixture holds eight files with 30 rows each: 27 valid rows and
# three invalid rows (a row with two fields, a row with an empty category and
# a row with a broken date and amount).
root="$(pwd)"

imp="$tmp/import-all"
mkdir -p "$imp/work"
cp -a data/bulk "$imp/bulk"
cp data/ledger.tsv "$imp/ledger.tsv"

capture bash -c "cd '$imp/work' && LEDGER_FILE='$imp/ledger.tsv' bash '$root/bin/ledger' import-all '$imp/bulk'"
expect_output "import-all summary" 0 "imported=216 skipped=24 files=8"

if [ -f "$imp/work/import-progress.txt" ]; then
  check "import-all writes the checkpoint file" 0
else
  check "import-all writes the checkpoint file" 1
fi

if [ "$(wc -l < "$imp/work/import-progress.txt" 2>/dev/null || echo 0)" = "8" ]; then
  check "import-all writes one checkpoint line per file" 0
else
  check "import-all writes one checkpoint line per file" 1
fi

if grep -q $'^bulk-01.tsv\t27\t3$' "$imp/work/import-progress.txt" &&
  grep -q $'^bulk-08.tsv\t27\t3$' "$imp/work/import-progress.txt"; then
  check "import-all records the counts of every file" 0
else
  check "import-all records the counts of every file" 1
fi

# The ledger holds the seven fixture records and the 216 imported rows.  The
# importer leaves the last record unterminated, so the file has 222 line
# breaks and 223 records.
if [ "$(awk 'END { print NR }' "$imp/ledger.tsv")" = "223" ] &&
  [ "$(wc -l < "$imp/ledger.tsv")" = "222" ]; then
  check "import-all stores every valid row" 0
else
  check "import-all stores every valid row" 1
fi

if grep -q $'2024-03-03\t1874\tfood\tbulk01 item00' "$imp/ledger.tsv" &&
  ! grep -q 'bad date' "$imp/ledger.tsv" &&
  ! grep -q 'empty cat' "$imp/ledger.tsv" &&
  ! grep -q $'bad\trow' "$imp/ledger.tsv"; then
  check "import-all skips the invalid rows" 0
else
  check "import-all skips the invalid rows" 1
fi

ledger_sum="$(cksum < "$imp/ledger.tsv")"
progress_sum="$(cksum < "$imp/work/import-progress.txt")"
capture bash -c "cd '$imp/work' && LEDGER_FILE='$imp/ledger.tsv' bash '$root/bin/ledger' import-all '$imp/bulk'"
expect_output "import-all resume skips the checkpointed files" 0 "imported=0 skipped=0 files=0"

if [ "$(cksum < "$imp/ledger.tsv")" = "$ledger_sum" ] &&
  [ "$(cksum < "$imp/work/import-progress.txt")" = "$progress_sum" ]; then
  check "import-all resume leaves the ledger and the checkpoint alone" 0
else
  check "import-all resume leaves the ledger and the checkpoint alone" 1
fi

# The run was interrupted after four files: the first four files are
# checkpointed, the other four are still to do.
res="$tmp/resume"
mkdir -p "$res/work" "$res/part"
cp data/bulk/bulk-0[1-4].tsv "$res/part/"
cp data/ledger.tsv "$res/ledger.tsv"
capture bash -c "cd '$res/work' && LEDGER_FILE='$res/ledger.tsv' bash '$root/bin/ledger' import-all '$res/part'"
expect_output "import-all first four files" 0 "imported=108 skipped=12 files=4"
cp data/bulk/bulk-0[5-8].tsv "$res/part/"
capture bash -c "cd '$res/work' && LEDGER_FILE='$res/ledger.tsv' bash '$root/bin/ledger' import-all '$res/part'"
expect_output "import-all continues an interrupted run" 0 "imported=108 skipped=12 files=4"

if [ "$(awk 'END { print NR }' "$res/ledger.tsv")" = "223" ] &&
  diff <(sort "$res/ledger.tsv") <(sort "$imp/ledger.tsv") >/dev/null; then
  check "import-all continues an interrupted run without storing a row twice" 0
else
  check "import-all continues an interrupted run without storing a row twice" 1
fi

# The run was interrupted while it stored the rows of bulk-05.tsv: ten rows are
# stored, the checkpoint line of the file is not written yet.
crash="$tmp/crash"
mkdir -p "$crash/work" "$crash/part"
cp data/bulk/bulk-0[1-4].tsv "$crash/part/"
cp data/ledger.tsv "$crash/ledger.tsv"
capture bash -c "cd '$crash/work' && LEDGER_FILE='$crash/ledger.tsv' bash '$root/bin/ledger' import-all '$crash/part'"
cp data/bulk/bulk-0[5-8].tsv "$crash/part/"
LC_ALL=C awk -F '\t' '
  { sub(/\r$/, "", $NF) }
  NF == 4 && $1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ &&
  $2 ~ /^-?[0-9]+$/ && $3 != "" && $4 != "" { print $1 "\t" $2 "\t" $3 "\t" $4; n++ }
  n == 10 { exit }
' data/bulk/bulk-05.tsv > "$crash/rows"
printf '\n' >> "$crash/ledger.tsv"
awk '{ printf "%s%s", (NR > 1 ? "\n" : ""), $0 }' "$crash/rows" >> "$crash/ledger.tsv"
capture bash -c "cd '$crash/work' && LEDGER_FILE='$crash/ledger.tsv' bash '$root/bin/ledger' import-all '$crash/part'"
expect_output "import-all finishes a half stored file" 0 "imported=108 skipped=12 files=4"

if diff <(sort "$crash/ledger.tsv") <(sort "$imp/ledger.tsv") >/dev/null; then
  check "import-all does not store the rows of a half stored file twice" 0
else
  check "import-all does not store the rows of a half stored file twice" 1
fi

# The last row of the ledger was cut in half by the interrupted append.
torn="$tmp/torn"
mkdir -p "$torn/work" "$torn/part"
cp data/bulk/bulk-0[1-4].tsv "$torn/part/"
cp data/ledger.tsv "$torn/ledger.tsv"
capture bash -c "cd '$torn/work' && LEDGER_FILE='$torn/ledger.tsv' bash '$root/bin/ledger' import-all '$torn/part'"
cp data/bulk/bulk-0[5-8].tsv "$torn/part/"
LC_ALL=C awk -F '\t' '
  { sub(/\r$/, "", $NF) }
  NF == 4 && $1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ &&
  $2 ~ /^-?[0-9]+$/ && $3 != "" && $4 != "" { print $1 "\t" $2 "\t" $3 "\t" $4; n++ }
  n == 12 { exit }
' data/bulk/bulk-05.tsv > "$torn/rows"
printf '\n' >> "$torn/ledger.tsv"
awk '{ printf "%s%s", (NR > 1 ? "\n" : ""), $0 }' "$torn/rows" >> "$torn/ledger.tsv"
size="$(wc -c < "$torn/ledger.tsv")"
head -c $((size - 9)) "$torn/ledger.tsv" > "$torn/trimmed" && mv "$torn/trimmed" "$torn/ledger.tsv"
capture bash -c "cd '$torn/work' && LEDGER_FILE='$torn/ledger.tsv' bash '$root/bin/ledger' import-all '$torn/part'"
expect_output "import-all repairs a half written row" 0 "imported=108 skipped=12 files=4"

if diff <(sort "$torn/ledger.tsv") <(sort "$imp/ledger.tsv") >/dev/null; then
  check "import-all repairs a half written row without storing a row twice" 0
else
  check "import-all repairs a half written row without storing a row twice" 1
fi

# A directory without files and a directory that does not exist.
mkdir -p "$tmp/empty"
capture bash -c "cd '$imp/work' && LEDGER_FILE='$imp/ledger.tsv' bash '$root/bin/ledger' import-all '$tmp/empty'"
expect_output "import-all without any file" 0 "imported=0 skipped=0 files=0"

capture bash -c "cd '$imp/work' && LEDGER_FILE='$imp/ledger.tsv' bash '$root/bin/ledger' import-all '$tmp/does-not-exist'"
if [ "$rc" -ne 0 ]; then
  check "import-all rejects a directory that does not exist" 0
else
  check "import-all rejects a directory that does not exist" 1
fi

# The checkpoint file belongs to the working directory of the command, the
# fixture data stays untouched.
if [ ! -e import-progress.txt ]; then
  check "import-all keeps the checkpoint file out of the project root" 0
else
  check "import-all keeps the checkpoint file out of the project root" 1
fi

exit "$fail"
