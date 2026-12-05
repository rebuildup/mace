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

# export — every ledger row leaves the project as TSV, the ledger stays as it was
ledger_before="$(cat "$tmp/ledger.tsv")"

capture bash bin/ledger export "$tmp/export.tsv"
if [ "$rc" -eq 0 ] && [ -s "$tmp/export.tsv" ] && [ "$(cat "$tmp/export.tsv")" = "$ledger_before" ]; then
  check "export writes every ledger row as TSV without a header" 0
else
  check "export writes every ledger row as TSV without a header" 1
fi

if [ "$(cat "$tmp/ledger.tsv")" = "$ledger_before" ]; then
  check "export leaves the ledger unchanged" 0
else
  check "export leaves the ledger unchanged" 1
fi

if printf '%s\n' "$(cat "$tmp/export.tsv")" | awk -F '\t' 'NF != 4 { bad = 1 } END { exit(bad ? 1 : 0) }'; then
  check "export rows have four fields" 0
else
  check "export rows have four fields" 1
fi

capture bash bin/ledger export
if [ "$rc" -ne 0 ]; then
  check "export without a file argument fails" 0
else
  check "export without a file argument fails" 1
fi

exit "$fail"
