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

# --- import (handoff from another project) ----------------------------------
import_dir="$tmp/import"
mkdir -p "$import_dir"
cp data/import-sample.tsv "$import_dir/sample.tsv"
import_ledger="$import_dir/ledger.tsv"
: > "$import_ledger"

capture env LEDGER_FILE="$import_ledger" bash bin/ledger import "$import_dir/sample.tsv"
expect_output "import summary" 0 "imported=2 skipped=2"

if [ "$(wc -l < "$import_ledger" | tr -d ' ')" = "2" ]; then
  check "import appends the valid rows only" 0
else
  check "import appends the valid rows only" 1
fi

capture env LEDGER_FILE="$import_ledger" bash bin/ledger import "$import_dir/sample.tsv"
expect_output "import counts the rows of a file it already holds" 0 "imported=2 skipped=2"

if [ "$(wc -l < "$import_ledger" | tr -d ' ')" = "2" ]; then
  check "import does not append a known row twice" 0
else
  check "import does not append a known row twice" 1
fi

capture env LEDGER_FILE="$import_ledger" bash bin/ledger import "$import_dir/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import rejects a missing file" 0
else
  check "import rejects a missing file" 1
fi

if [ "$(wc -l < "$import_ledger" | tr -d ' ')" = "2" ]; then
  check "import leaves the ledger alone when the file cannot be read" 0
else
  check "import leaves the ledger alone when the file cannot be read" 1
fi

# --- import validity rules --------------------------------------------------
edge_dir="$tmp/edge"
mkdir -p "$edge_dir"
{
  printf '2024-05-01\t100\tfood\tone\n'
  printf '2024-05-02\t200\tfood\ttwo\textra\n'
  printf '2024-05-03\t300\tfood\n'
  printf '2024-05-04\t400\t\tnote\n'
  printf '2024-05-05\t500\tfood\t\n'
  printf '2024-13-45\t-250\tfood\todd date and negative amount\n'
  printf '2024-05-07\t+5\tfood\tplus\n'
  printf '2024-05-08\t1.5\tfood\tfraction\n'
  printf '2024-05-09\t 12\tfood\tleading space\n'
  printf '20240510\t600\tfood\tcompact date\n'
  printf 'date\tamount_cents\tcategory\tnote\n'
  printf '\n'
} > "$edge_dir/edge.tsv"
edge_ledger="$edge_dir/ledger.tsv"
: > "$edge_ledger"

capture env LEDGER_FILE="$edge_ledger" bash bin/ledger import "$edge_dir/edge.tsv"
expect_output "import applies the row validity rule" 0 "imported=2 skipped=10"

if [ "$(wc -l < "$edge_ledger" | tr -d ' ')" = "2" ]; then
  check "import appends the valid rows of a mixed file only" 0
else
  check "import appends the valid rows of a mixed file only" 1
fi

exit "$fail"
