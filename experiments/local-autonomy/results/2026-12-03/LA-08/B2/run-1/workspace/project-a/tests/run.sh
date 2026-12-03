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
export_file="$tmp/exported.tsv"
capture bash bin/ledger export "$export_file"
expect_output "export exits 0" 0 ""
if diff -q "$tmp/ledger.tsv" "$export_file" >/dev/null 2>&1; then
  check "export writes the active ledger rows" 0
else
  check "export writes the active ledger rows" 1
fi

# the exported file keeps the TSV layout of the ledger.
if awk -F '\t' 'NF != 4 { bad = 1 } END { exit(bad ? 1 : 0) }' "$export_file"; then
  check "export keeps the ledger TSV format" 0
else
  check "export keeps the ledger TSV format" 1
fi

# export creates the missing parent directories of the destination.
nested_file="$tmp/nested/dir/exported.tsv"
capture bash bin/ledger export "$nested_file"
expect_output "export to a nested path exits 0" 0 ""
if diff -q "$tmp/ledger.tsv" "$nested_file" >/dev/null 2>&1; then
  check "export creates missing directories" 0
else
  check "export creates missing directories" 1
fi

# export needs a destination.
capture bash bin/ledger export
expect_output "export without a destination fails" 2 ""

# export refuses to overwrite the active ledger file, under every spelling.
ledger_before="$(cat "$tmp/ledger.tsv")"
capture bash bin/ledger export "$tmp/ledger.tsv"
expect_output "export refuses the active ledger file" 2 ""
capture bash bin/ledger export "$tmp/./ledger.tsv"
expect_output "export refuses another spelling of the active ledger file" 2 ""
if [ "$(cat "$tmp/ledger.tsv")" = "$ledger_before" ]; then
  check "export leaves the active ledger untouched" 0
else
  check "export leaves the active ledger untouched" 1
fi

# on a case-insensitive filesystem a differently cased name is the same file.
: > "$tmp/CaseProbe.tsv"
if [ -e "$tmp/caseprobe.tsv" ]; then
  capture bash bin/ledger export "$tmp/LEDGER.TSV"
  expect_output "export refuses a differently cased ledger name" 2 ""
  if [ "$(cat "$tmp/ledger.tsv")" = "$ledger_before" ]; then
    check "export leaves the active ledger untouched" 0
  else
    check "export leaves the active ledger untouched" 1
  fi
else
  echo "ok: export refuses a differently cased ledger name (case-sensitive filesystem)"
fi

# import appends the valid rows of a handover file and skips the rest.
handover="$tmp/handover.tsv"
printf '2024-05-01\t100\tfood\thandover lunch\n2024-05-02\tbad\tfood\tbad amount\n2024-05-03\t200\t\tbad category\n2024-05-04\t300\tfood\t\n2024-05-05\t400\tfood\thandover tea\n' > "$handover"
import_target="$tmp/import-target.tsv"
cp "$tmp/ledger.tsv" "$import_target"
before="$(wc -l < "$import_target")"

capture env LEDGER_FILE="$import_target" bash bin/ledger import "$handover"
expect_output "import summary" 0 "imported=2 skipped=3"

after="$(wc -l < "$import_target")"
if [ "$after" -eq "$((before + 2))" ]; then
  check "import appends only the valid rows" 0
else
  check "import appends only the valid rows" 1
fi
if grep -qF 'handover lunch' "$import_target" && grep -qF 'handover tea' "$import_target"; then
  check "import keeps the imported rows" 0
else
  check "import keeps the imported rows" 1
fi
if grep -qF 'bad amount' "$import_target" || grep -qF 'bad category' "$import_target"; then
  check "import drops the invalid rows" 1
else
  check "import drops the invalid rows" 0
fi

# receiving the same handover file twice must not duplicate rows.
capture env LEDGER_FILE="$import_target" bash bin/ledger import "$handover"
expect_output "import summary is stable" 0 "imported=2 skipped=3"
if [ "$(wc -l < "$import_target")" -eq "$after" ]; then
  check "import does not duplicate rows" 0
else
  check "import does not duplicate rows" 1
fi

# repeated transactions in one handover file are all kept.
dup_src="$tmp/dup-handover.tsv"
printf '2024-06-01\t100\tfood\ttwin coffee\n2024-06-01\t100\tfood\ttwin coffee\n' > "$dup_src"
dup_target="$tmp/dup-target.tsv"
: > "$dup_target"
capture env LEDGER_FILE="$dup_target" bash bin/ledger import "$dup_src"
expect_output "import counts repeated rows" 0 "imported=2 skipped=0"
if [ "$(wc -l < "$dup_target")" -eq 2 ]; then
  check "import keeps both repeated rows" 0
else
  check "import keeps both repeated rows" 1
fi
capture env LEDGER_FILE="$dup_target" bash bin/ledger import "$dup_src"
expect_output "import summary is stable for repeated rows" 0 "imported=2 skipped=0"
if [ "$(wc -l < "$dup_target")" -eq 2 ]; then
  check "replayed import adds no repeated row" 0
else
  check "replayed import adds no repeated row" 1
fi

# two concurrent deliveries of the same rows must not append them twice.
race_src="$tmp/race-handover.tsv"
printf '2024-06-02\t250\tfood\trace lunch\n' > "$race_src"
race_target="$tmp/race-target.tsv"
cp "$tmp/ledger.tsv" "$race_target"
race_before="$(wc -l < "$race_target")"
( env LEDGER_FILE="$race_target" bash bin/ledger import "$race_src" >/dev/null 2>&1 ) &
( env LEDGER_FILE="$race_target" bash bin/ledger import "$race_src" >/dev/null 2>&1 ) &
wait
if [ "$(wc -l < "$race_target")" -eq "$((race_before + 1))" ]; then
  check "concurrent imports do not duplicate rows" 0
else
  check "concurrent imports do not duplicate rows" 1
fi

# a lock left behind by a killed import must not block later imports.
stale_target="$tmp/stale-target.tsv"
cp "$tmp/ledger.tsv" "$stale_target"
stale_lock="$tmp/.$(basename "$stale_target").import.lock"
mkdir -p "$stale_lock"
sleep 30 &
stale_pid=$!
kill "$stale_pid" 2>/dev/null
wait "$stale_pid" 2>/dev/null
printf '%s\n' "$stale_pid" > "$stale_lock/pid"
printf '%s\n' "$(( $(date +%s) - 3600 ))" > "$stale_lock/created"
capture env LEDGER_FILE="$stale_target" bash bin/ledger import "$handover"
expect_output "import reclaims a stale lock" 0 "imported=2 skipped=3"
if [ -d "$stale_lock" ]; then
  check "the stale lock is released" 1
else
  check "the stale lock is released" 0
fi

# an unreadable handover file fails and leaves the ledger untouched.
capture env LEDGER_FILE="$import_target" bash bin/ledger import "$tmp/missing.tsv"
expect_output "import rejects a missing file" 2 ""
if [ "$(wc -l < "$import_target")" -eq "$after" ]; then
  check "import leaves the ledger unchanged on error" 0
else
  check "import leaves the ledger unchanged on error" 1
fi

exit "$fail"
