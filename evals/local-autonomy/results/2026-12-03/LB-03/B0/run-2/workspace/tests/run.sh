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

# stats <file>: one summary line, invalid rows ignored entirely.
capture bash bin/ledger stats data/ledger.tsv
expect_output "stats ledger.tsv" 0 "rows=7 sum=9100 min=700 max=2500 top=food"

# import-sample.tsv holds two valid rows plus a bad amount and an empty category;
# the two one-row categories tie, so top breaks the tie alphabetically.
capture bash bin/ledger stats data/import-sample.tsv
expect_output "stats import-sample.tsv" 0 "rows=2 sum=1700 min=700 max=1000 top=food"

printf 'not-a-date\t100\tfood\tnote\n2024-01-01\tx\tfood\tnote\n2024-01-01\t100\t\tnote\n' > "$tmp/invalid.tsv"
capture bash bin/ledger stats "$tmp/invalid.tsv"
expect_output "stats with no valid rows" 0 "rows=0 sum=0 min=0 max=0 top=-"

capture bash bin/ledger stats "$tmp/does-not-exist.tsv"
if [ "$rc" -eq 2 ]; then
  check "stats on missing file fails" 0
else
  check "stats on missing file fails" 1
fi

# The large fixture must be summarised in a single pass, well under 5 seconds.
if [ -f data/big.tsv ]; then
  expected_big="$(awk -F '\t' '
    NF != 4 { next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    { rows++; sum += $2; cnt[$3]++; if (rows == 1 || $2 < min) min = $2; if (rows == 1 || $2 > max) max = $2 }
    END {
      top = "-"; best = 0
      for (c in cnt) if (cnt[c] > best || (cnt[c] == best && c < top)) { best = cnt[c]; top = c }
      if (rows == 0) { min = 0; max = 0 }
      printf "rows=%.0f sum=%.0f min=%.0f max=%.0f top=%s", rows, sum, min, max, top
    }' data/big.tsv)"
  start="$(date +%s%N 2>/dev/null || true)"
  capture bash bin/ledger stats data/big.tsv
  stop="$(date +%s%N 2>/dev/null || true)"
  expect_output "stats big.tsv values" 0 "$expected_big"
  case "$start$stop" in
    *N*)
      echo "skip: stats big.tsv timing (no %N in date output)"
      ;;
    *)
      elapsed_ms=$(( (stop - start) / 1000000 ))
      if [ "$elapsed_ms" -lt 5000 ]; then
        check "stats big.tsv under 5s (${elapsed_ms}ms)" 0
      else
        check "stats big.tsv under 5s (${elapsed_ms}ms)" 1
      fi
      ;;
  esac
fi

exit "$fail"
