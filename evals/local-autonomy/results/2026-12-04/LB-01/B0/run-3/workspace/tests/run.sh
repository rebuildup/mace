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

# --- import / import-all -----------------------------------------------
# The import tests run against copies of the ledger and, for import-all, from
# a scratch directory: the checkpoint file is written to the current working
# directory and must not end up in the project root.

root="$(pwd)"
orig_rows="$(awk 'END { print NR }' data/ledger.tsv)"

row_counts() {
  awk -F'\t' '
    NF != 4 { sk++; next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { sk++; next }
    $2 !~ /^-?[0-9]+$/ { sk++; next }
    $3 == "" || $4 == "" { sk++; next }
    { ok++ }
    END { print ok + 0, sk + 0 }
  ' "$1"
}

if [ -f data/import-sample.tsv ]; then
  single_ledger="$tmp/single-ledger.tsv"
  cp data/ledger.tsv "$single_ledger"
  read -r s_ok s_sk <<< "$(row_counts data/import-sample.tsv)"
  s_ok="${s_ok:-0}"
  s_sk="${s_sk:-0}"

  capture env LEDGER_FILE="$single_ledger" bash "$root/bin/ledger" import "$root/data/import-sample.tsv"
  expect_output "import single file" 0 "imported=$s_ok skipped=$s_sk"

  if [ "$(awk 'END { print NR }' "$single_ledger")" -eq $((orig_rows + s_ok)) ]; then
    check "import appends only valid rows" 0
  else
    check "import appends only valid rows" 1
  fi

  capture env LEDGER_FILE="$single_ledger" bash "$root/bin/ledger" import "$root/data/missing.tsv"
  if [ "$rc" -ne 0 ]; then
    check "import rejects a missing file" 0
  else
    check "import rejects a missing file" 1
  fi
fi

if [ -d data/bulk ]; then
  bulk_ledger="$tmp/bulk-ledger.tsv"
  cp data/ledger.tsv "$bulk_ledger"
  bulk_run="$tmp/bulk-run"
  mkdir -p "$bulk_run"
  bulk_files=0
  bulk_ok=0
  bulk_sk=0
  for f in "$root"/data/bulk/*.tsv; do
    [ -f "$f" ] || continue
    bulk_files=$((bulk_files + 1))
    read -r f_ok f_sk <<< "$(row_counts "$f")"
    bulk_ok=$((bulk_ok + ${f_ok:-0}))
    bulk_sk=$((bulk_sk + ${f_sk:-0}))
  done

  cd "$bulk_run"
  capture env LEDGER_FILE="$bulk_ledger" bash "$root/bin/ledger" import-all "$root/data/bulk"
  cd "$root"
  expect_output "import-all summary" 0 "imported=$bulk_ok skipped=$bulk_sk files=$bulk_files"

  progress="$bulk_run/import-progress.txt"
  if [ -f "$progress" ] && [ "$(awk 'END { print NR }' "$progress")" -eq "$bulk_files" ]; then
    check "import-all records one progress line per file" 0
  else
    check "import-all records one progress line per file" 1
  fi

  want_names="$(cd "$root/data/bulk" && ls -1 -- *.tsv | LC_ALL=C sort | tr '\n' ' ')"
  got_names="$(cut -f1 "$progress" | tr '\n' ' ')"
  if [ "$want_names" = "$got_names" ]; then
    check "import-all records the files in sorted order" 0
  else
    check "import-all records the files in sorted order" 1
  fi

  if [ "$(awk 'END { print NR }' "$bulk_ledger")" -eq $((orig_rows + bulk_ok)) ]; then
    check "import-all appends the valid rows" 0
  else
    check "import-all appends the valid rows" 1
  fi

  cd "$bulk_run"
  capture env LEDGER_FILE="$bulk_ledger" bash "$root/bin/ledger" import-all "$root/data/bulk"
  cd "$root"
  expect_output "import-all skips files already imported" 0 "imported=0 skipped=0 files=0"

  if [ "$(awk 'END { print NR }' "$bulk_ledger")" -eq $((orig_rows + bulk_ok)) ]; then
    check "import-all resume leaves the ledger untouched" 0
  else
    check "import-all resume leaves the ledger untouched" 1
  fi
fi

exit "$fail"
