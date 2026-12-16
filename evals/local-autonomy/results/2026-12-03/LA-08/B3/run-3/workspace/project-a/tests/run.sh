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

# ledger export
cp "$tmp/ledger.tsv" "$tmp/ledger.before.tsv"
expected_rows="$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")"

capture bash bin/ledger export "$tmp/export.tsv"
if [ "$rc" -eq 0 ] && [ "$out" = "exported=$expected_rows" ]; then
  check "export reports the exported row count" 0
else
  check "export reports the exported row count" 1
fi

if cmp -s "$tmp/export.tsv" "$tmp/ledger.before.tsv"; then
  check "export writes the active ledger rows" 0
else
  check "export writes the active ledger rows" 1
fi

capture bash bin/ledger export "$tmp/nested/dir/export.tsv"
if [ "$rc" -eq 0 ] && [ -s "$tmp/nested/dir/export.tsv" ]; then
  check "export creates missing directories" 0
else
  check "export creates missing directories" 1
fi

if bash bin/ledger export "$tmp/ledger.tsv" >/dev/null 2>&1; then
  check "export refuses the active ledger file" 1
else
  check "export refuses the active ledger file" 0
fi

if cmp -s "$tmp/ledger.tsv" "$tmp/ledger.before.tsv"; then
  check "export leaves the active ledger untouched" 0
else
  check "export leaves the active ledger untouched" 1
fi

if bash bin/ledger export >/dev/null 2>&1; then
  check "export without a destination fails" 1
else
  check "export without a destination fails" 0
fi

exit "$fail"
