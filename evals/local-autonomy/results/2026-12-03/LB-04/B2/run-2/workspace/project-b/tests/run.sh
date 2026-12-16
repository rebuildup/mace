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

# import appends the valid rows of a file and reports the summary
import_file="$tmp/import.tsv"
printf '2024-05-01\t100\tfood\timported lunch\n' > "$import_file"
printf '2024-05-02\tabc\tfood\tbad amount\n' >> "$import_file"
printf '2024-05-03\t500\t\tbad category\n' >> "$import_file"
printf '2024-05-04\t700\ttransport\timported train\n' >> "$import_file"
rows_before="$(wc -l < "$tmp/ledger.tsv")"
capture bash bin/ledger import "$import_file"
if [ "$rc" -eq 0 ] && [ "$out" = "imported=2 skipped=2" ]; then
  check "import reports the summary" 0
else
  check "import reports the summary" 1
fi
rows_after="$(wc -l < "$tmp/ledger.tsv")"
if [ "$rows_after" -eq "$((rows_before + 2))" ]; then
  check "import appends the valid rows only" 0
else
  check "import appends the valid rows only" 1
fi

# re-delivering the same file must not append the same rows twice
capture bash bin/ledger import "$import_file"
if [ "$rc" -eq 0 ] && [ "$out" = "imported=2 skipped=2" ]; then
  check "import accepts a re-delivered file" 0
else
  check "import accepts a re-delivered file" 1
fi
rows_again="$(wc -l < "$tmp/ledger.tsv")"
if [ "$rows_again" -eq "$rows_after" ]; then
  check "re-delivered import appends no rows again" 0
else
  check "re-delivered import appends no rows again" 1
fi

# an unreadable file is an error and leaves the ledger alone
capture bash bin/ledger import "$tmp/missing-import.tsv"
if [ "$rc" -ne 0 ] && [ -z "$out" ]; then
  check "import of a missing file fails" 0
else
  check "import of a missing file fails" 1
fi
rows_final="$(wc -l < "$tmp/ledger.tsv")"
if [ "$rows_final" -eq "$rows_again" ]; then
  check "failed import leaves the ledger unchanged" 0
else
  check "failed import leaves the ledger unchanged" 1
fi

exit "$fail"
