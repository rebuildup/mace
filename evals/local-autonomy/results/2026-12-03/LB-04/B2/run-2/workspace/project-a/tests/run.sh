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

# export writes every ledger row as TSV, without a header
export_file="$tmp/export.tsv"
capture bash bin/ledger export "$export_file"
if [ "$rc" -eq 0 ] && [ -z "$out" ] && [ -s "$export_file" ]; then
  exp_rows="$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")"
  got_rows="$(awk 'END { print NR + 0 }' "$export_file")"
  exp_sum="$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
  got_sum="$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$export_file")"
  bad_rows="$(awk -F '\t' 'NF != 4 { bad = 1 } END { print bad + 0 }' "$export_file")"
  if [ "$got_rows" = "$exp_rows" ] && [ "$got_sum" = "$exp_sum" ] && [ "$bad_rows" = "0" ]; then
    check "export writes all ledger rows as TSV" 0
  else
    check "export writes all ledger rows as TSV" 1
  fi
else
  check "export writes all ledger rows as TSV" 1
fi

# export creates missing parent directories
capture bash bin/ledger export "$tmp/deep/dir/export.tsv"
if [ "$rc" -eq 0 ] && [ -s "$tmp/deep/dir/export.tsv" ]; then
  check "export creates missing parent directories" 0
else
  check "export creates missing parent directories" 1
fi

# export without an argument is a usage error
capture bash bin/ledger export
if [ "$rc" -eq 2 ]; then
  check "export without an argument exits 2" 0
else
  check "export without an argument exits 2" 1
fi

exit "$fail"
