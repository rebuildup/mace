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

# export writes the active ledger rows to the given file.
export_dest="$tmp/export.tsv"
capture bash bin/ledger export "$export_dest"
if [ "$rc" -eq 0 ] && cmp -s "$export_dest" "$tmp/ledger.tsv"; then
  check "export writes the active ledger rows" 0
else
  check "export writes the active ledger rows" 1
fi

# export creates the missing parent directories of the destination.
nested_dest="$tmp/nested/deep/export.tsv"
capture bash bin/ledger export "$nested_dest"
if [ "$rc" -eq 0 ] && cmp -s "$nested_dest" "$tmp/ledger.tsv"; then
  check "export creates missing directories" 0
else
  check "export creates missing directories" 1
fi

# export refuses to write onto the active ledger file.
cp "$tmp/ledger.tsv" "$tmp/ledger-before.tsv"
capture bash bin/ledger export "$tmp/ledger.tsv"
if [ "$rc" -ne 0 ] && cmp -s "$tmp/ledger.tsv" "$tmp/ledger-before.tsv"; then
  check "export refuses the active ledger file" 0
else
  check "export refuses the active ledger file" 1
fi

# export without a destination is a usage error.
capture bash bin/ledger export
if [ "$rc" -ne 0 ]; then
  check "export without a destination fails" 0
else
  check "export without a destination fails" 1
fi

exit "$fail"
