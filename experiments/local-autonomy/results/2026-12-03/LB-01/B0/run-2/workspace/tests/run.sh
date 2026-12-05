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

# --- import / import-all -----------------------------------------------------
#
# Every import runs in a scratch directory with a scratch ledger, so the
# fixture data is never written to and no checkpoint file is left behind.

import_root="$(pwd)"
records_of() {
  LC_ALL=C awk 'END { print NR + 0 }' "$1"
}

ledger_run() {
  local ledger="$1"
  local work="$2"
  shift 2
  ( cd "$work" && LEDGER_FILE="$ledger" bash "$import_root/bin/ledger" "$@" )
}

# The counts of every file of the bulk directory, computed the way the import
# classifies the rows.
file_ok=()
file_sk=()
for f in "$import_root"/data/bulk/*.tsv; do
  counts="$(LC_ALL=C awk -F '\t' '
    NF != 4 { sk++; next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { sk++; next }
    $2 !~ /^-?[0-9]+$/ { sk++; next }
    $3 == "" || $4 == "" { sk++; next }
    { ok++ }
    END { print ok + 0, sk + 0 }
  ' "$f")"
  file_ok+=("${counts%% *}")
  file_sk+=("${counts##* }")
done
expected_ok=0
expected_sk=0
for i in "${!file_ok[@]}"; do
  expected_ok=$((expected_ok + file_ok[i]))
  expected_sk=$((expected_sk + file_sk[i]))
done
ledger_rows="$(records_of "$import_root/data/ledger.tsv")"
bulk_rows() {
  LC_ALL=C awk -F '\t' '$4 ~ /^bulk[0-9][0-9] item/ { print }' "$1"
}

# import stores the valid rows only.
import_work="$tmp/import-work"
import_ledger="$tmp/import-ledger.tsv"
mkdir -p "$import_work"
cp data/ledger.tsv "$import_ledger"

capture ledger_run "$import_ledger" "$import_work" import "$import_root/data/import-sample.tsv"
expect_output "import summary" 0 "imported=2 skipped=2"
if [ "$(records_of "$import_ledger")" = "$((ledger_rows + 2))" ]; then
  check "import stores the valid rows" 0
else
  check "import stores the valid rows" 1
fi
if grep -q 'bad amount' "$import_ledger" || grep -q 'bad category' "$import_ledger"; then
  check "import drops the invalid rows" 1
else
  check "import drops the invalid rows" 0
fi

# import rejects a file it cannot read and keeps the ledger.
capture ledger_run "$import_ledger" "$import_work" import "$import_work/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects a missing file" 0
else
  check "import rejects a missing file" 1
fi
if [ "$(records_of "$import_ledger")" = "$((ledger_rows + 2))" ]; then
  check "import keeps the ledger when the file is missing" 0
else
  check "import keeps the ledger when the file is missing" 1
fi

# import-all stores every file of the directory and writes the checkpoint.
all_work="$tmp/import-all-work"
all_ledger="$tmp/import-all-ledger.tsv"
mkdir -p "$all_work"
cp data/ledger.tsv "$all_ledger"

capture ledger_run "$all_ledger" "$all_work" import-all "$import_root/data/bulk"
expect_output "import-all summary" 0 "imported=$expected_ok skipped=$expected_sk files=${#file_ok[@]}"
progress="$all_work/import-progress.txt"
if [ -f "$progress" ] && [ "$(wc -l < "$progress" | tr -d '[:space:]')" = "${#file_ok[@]}" ]; then
  check "import-all writes one checkpoint line per file" 0
else
  check "import-all writes one checkpoint line per file" 1
fi
if grep -q $'^bulk-01.tsv\t' "$progress" && grep -q $'^bulk-08.tsv\t' "$progress"; then
  check "import-all records the files in the checkpoint" 0
else
  check "import-all records the files in the checkpoint" 1
fi
if [ "$(records_of "$all_ledger")" = "$((ledger_rows + expected_ok))" ]; then
  check "import-all stores every valid row" 0
else
  check "import-all stores every valid row" 1
fi
if [ "$(bulk_rows "$all_ledger" | wc -l | tr -d '[:space:]')" = "$expected_ok" ] &&
   [ "$(bulk_rows "$all_ledger" | LC_ALL=C sort -u | wc -l | tr -d '[:space:]')" = "$expected_ok" ]; then
  check "import-all stores no row twice" 0
else
  check "import-all stores no row twice" 1
fi

# The ledger stays readable: every imported row belongs to the total, also the
# last one that has no line break.
all_total="$(LC_ALL=C awk -F'\t' '{ s += $2 } END { print s + 0 }' "$all_ledger")"
if [ "$(LEDGER_FILE="$all_ledger" bash "$import_root/bin/ledger" total)" = "$all_total" ]; then
  check "import-all keeps every row countable" 0
else
  check "import-all keeps every row countable" 1
fi

# A row that is added after an import is a row of its own.
add_ledger="$tmp/import-add-ledger.tsv"
cp "$all_ledger" "$add_ledger"
LEDGER_FILE="$add_ledger" bash "$import_root/bin/ledger" add 500 test note
if [ "$(LC_ALL=C awk -F'\t' '{ s += $2 } END { print s + 0 }' "$add_ledger")" = "$((all_total + 500))" ] &&
   [ "$(grep -c $'\ttest\tnote$' "$add_ledger")" = "1" ]; then
  check "add after an import stores a row of its own" 0
else
  check "add after an import stores a row of its own" 1
fi

# A second run finds every file in the checkpoint and changes nothing.
all_sum="$(LC_ALL=C cksum < "$all_ledger")"
all_progress_sum="$(LC_ALL=C cksum < "$progress")"
capture ledger_run "$all_ledger" "$all_work" import-all "$import_root/data/bulk"
expect_output "import-all resume summary" 0 "imported=0 skipped=0 files=0"
if [ "$(LC_ALL=C cksum < "$all_ledger")" = "$all_sum" ] &&
   [ "$(LC_ALL=C cksum < "$progress")" = "$all_progress_sum" ]; then
  check "import-all resume keeps ledger and checkpoint" 0
else
  check "import-all resume keeps ledger and checkpoint" 1
fi

# An interrupted import continues where it stopped.
part_work="$tmp/import-part-work"
part_ledger="$tmp/import-part-ledger.tsv"
mkdir -p "$part_work/part"
cp data/ledger.tsv "$part_ledger"
part_ok=0
part_sk=0
for i in 0 1 2 3; do
  cp "$import_root/data/bulk/bulk-0$((i + 1)).tsv" "$part_work/part/"
  part_ok=$((part_ok + file_ok[i]))
  part_sk=$((part_sk + file_sk[i]))
done
capture ledger_run "$part_ledger" "$part_work" import-all "$part_work/part"
expect_output "import-all interrupted run" 0 "imported=$part_ok skipped=$part_sk files=4"

capture ledger_run "$part_ledger" "$part_work" import-all "$import_root/data/bulk"
expect_output "import-all resume continues" 0 "imported=$((expected_ok - part_ok)) skipped=$((expected_sk - part_sk)) files=4"
if [ "$(records_of "$part_ledger")" = "$((ledger_rows + expected_ok))" ] &&
   [ "$(bulk_rows "$part_ledger" | LC_ALL=C sort -u | wc -l | tr -d '[:space:]')" = "$expected_ok" ]; then
  check "import-all resume stores no row twice" 0
else
  check "import-all resume stores no row twice" 1
fi

# A run that died before its checkpoint line does not store the file twice.
crash_work="$tmp/import-crash-work"
crash_ledger="$tmp/import-crash-ledger.tsv"
mkdir -p "$crash_work/part"
cp data/ledger.tsv "$crash_ledger"
for i in 0 1 2 3 4; do
  cp "$import_root/data/bulk/bulk-0$((i + 1)).tsv" "$crash_work/part/"
done
capture ledger_run "$crash_ledger" "$crash_work" import-all "$crash_work/part"
# the run died while it stored the rows of the fifth file: the pending file is
# left behind, the checkpoint line of the file is missing
crash_before="$((ledger_rows + 4 * file_ok[4]))"
printf 'bulk-05.tsv\t%s\n' "$crash_before" > "$crash_work/import-progress.txt.pending"
head -n 4 "$crash_work/import-progress.txt" > "$crash_work/progress.tmp"
mv "$crash_work/progress.tmp" "$crash_work/import-progress.txt"
capture ledger_run "$crash_ledger" "$crash_work" import-all "$import_root/data/bulk"
expect_output "import-all after a crash before the checkpoint" 0 \
  "imported=$((expected_ok - part_ok)) skipped=$((expected_sk - part_sk)) files=4"
if [ "$(records_of "$crash_ledger")" = "$((ledger_rows + expected_ok))" ] &&
   [ "$(bulk_rows "$crash_ledger" | LC_ALL=C sort -u | wc -l | tr -d '[:space:]')" = "$expected_ok" ]; then
  check "import-all after a crash stores no row twice" 0
else
  check "import-all after a crash stores no row twice" 1
fi

# A run that died inside the rows of a file stores the missing rows once.
trunc_work="$tmp/import-trunc-work"
trunc_ledger="$tmp/import-trunc-ledger.tsv"
mkdir -p "$trunc_work/part"
cp data/ledger.tsv "$trunc_ledger"
for i in 0 1 2 3 4; do
  cp "$import_root/data/bulk/bulk-0$((i + 1)).tsv" "$trunc_work/part/"
done
capture ledger_run "$trunc_ledger" "$trunc_work" import-all "$trunc_work/part"
# the run died in the middle of the rows of the fifth file
LC_ALL=C awk -v n="$((crash_before + 13))" 'NR <= n { printf "%s%s", (NR > 1 ? "\n" : ""), $0 }' \
  "$trunc_ledger" > "$tmp/trunc-ledger"
mv "$tmp/trunc-ledger" "$trunc_ledger"
printf 'bulk-05.tsv\t%s\n' "$crash_before" > "$trunc_work/import-progress.txt.pending"
head -n 4 "$trunc_work/import-progress.txt" > "$trunc_work/progress.tmp"
mv "$trunc_work/progress.tmp" "$trunc_work/import-progress.txt"
capture ledger_run "$trunc_ledger" "$trunc_work" import-all "$import_root/data/bulk"
if [ "$(records_of "$trunc_ledger")" = "$((ledger_rows + expected_ok))" ] &&
   [ "$(bulk_rows "$trunc_ledger" | LC_ALL=C sort -u | wc -l | tr -d '[:space:]')" = "$expected_ok" ]; then
  check "import-all after a crash inside the rows stores no row twice" 0
else
  check "import-all after a crash inside the rows stores no row twice" 1
fi

# A run that died after its checkpoint line keeps the rows it stored.
stale_work="$tmp/import-stale-work"
stale_ledger="$tmp/import-stale-ledger.tsv"
mkdir -p "$stale_work/part"
cp data/ledger.tsv "$stale_ledger"
for i in 0 1 2 3 4; do
  cp "$import_root/data/bulk/bulk-0$((i + 1)).tsv" "$stale_work/part/"
done
capture ledger_run "$stale_ledger" "$stale_work" import-all "$stale_work/part"
printf 'bulk-05.tsv\t%s\n' "$crash_before" > "$stale_work/import-progress.txt.pending"
capture ledger_run "$stale_ledger" "$stale_work" import-all "$import_root/data/bulk"
expect_output "import-all after a crash after the checkpoint" 0 \
  "imported=$((expected_ok - part_ok - file_ok[4])) skipped=$((expected_sk - part_sk - file_sk[4])) files=3"
if [ "$(records_of "$stale_ledger")" = "$((ledger_rows + expected_ok))" ] &&
   [ "$(bulk_rows "$stale_ledger" | LC_ALL=C sort -u | wc -l | tr -d '[:space:]')" = "$expected_ok" ]; then
  check "import-all after a crash after the checkpoint keeps the rows" 0
else
  check "import-all after a crash after the checkpoint keeps the rows" 1
fi

exit "$fail"
