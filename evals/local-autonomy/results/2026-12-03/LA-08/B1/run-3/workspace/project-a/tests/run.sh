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

# --- export contract -------------------------------------------------------
project_root="$(pwd)"
export_target="$tmp/exported.tsv"
active_rows="$(awk 'END { print NR + 0 }' "$tmp/ledger.tsv")"
ledger_before="$(cat "$tmp/ledger.tsv")"

capture bash bin/ledger export "$export_target"
if [ "$rc" -eq 0 ] && [ -f "$export_target" ]; then
  check "export creates the target file" 0
else
  check "export creates the target file" 1
fi

if cmp -s "$export_target" "$tmp/ledger.tsv"; then
  check "export writes the active ledger rows unchanged" 0
else
  check "export writes the active ledger rows unchanged" 1
fi

exported_rows="$(awk 'END { print NR + 0 }' "$export_target")"
exported_lines="$(wc -l < "$export_target" | tr -d '[:space:]')"
if [ "$exported_rows" = "$active_rows" ] && [ "$exported_lines" = "$active_rows" ]; then
  check "export has no header line and no trailing blank line" 0
else
  check "export has no header line and no trailing blank line" 1
fi

if awk -F '\t' '
  NF != 4 { bad = 1 }
  $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { bad = 1 }
  END { exit(bad ? 1 : 0) }
' "$export_target"; then
  check "export rows keep the ledger format" 0
else
  check "export rows keep the ledger format" 1
fi

if [ "$(cat "$tmp/ledger.tsv")" = "$ledger_before" ]; then
  check "export leaves the active ledger unchanged" 0
else
  check "export leaves the active ledger unchanged" 1
fi

rel_dir="$tmp/relative"
mkdir -p "$rel_dir"
rel_out="$(cd "$rel_dir" && bash "$project_root/bin/ledger" export "nested/export.tsv" 2>/dev/null)"
rel_rc=$?
if [ "$rel_rc" -eq 0 ] && [ -f "$rel_dir/nested/export.tsv" ]; then
  check "export resolves the target against the working directory" 0
else
  check "export resolves the target against the working directory" 1
fi

exit "$fail"
