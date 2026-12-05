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

# stats -------------------------------------------------------------------

capture bash bin/ledger stats data/ledger.tsv
expect_output "stats ledger.tsv" 0 "rows=7 sum=9100 min=700 max=2500 top=food"

capture bash bin/ledger stats data/import-sample.tsv
expect_output "stats import-sample skips invalid rows" 0 "rows=2 sum=1700 min=700 max=1000 top=food"

printf '2024-05-05\t-500\tfood\trefund\n2024-05-06\t900\tfood\tmeal\n' > "$tmp/negative.tsv"
capture bash bin/ledger stats "$tmp/negative.tsv"
expect_output "stats handles negative amounts" 0 "rows=2 sum=400 min=-500 max=900 top=food"

printf 'bad\trow\n2024-05-07\tnot-a-number\tfood\tnote\n2024-05-08\t100\t\tnote\n2024-05-09\t100\tfood\n' > "$tmp/invalid.tsv"
capture bash bin/ledger stats "$tmp/invalid.tsv"
expect_output "stats ignores every invalid row" 0 "rows=0 sum=0 min=0 max=0 top=-"

: > "$tmp/empty.tsv"
capture bash bin/ledger stats "$tmp/empty.tsv"
expect_output "stats on empty file" 0 "rows=0 sum=0 min=0 max=0 top=-"

capture bash bin/ledger stats "$tmp/does-not-exist.tsv"
if [ "$rc" -ne 0 ]; then
  check "stats on missing file fails" 0
else
  check "stats on missing file fails" 1
fi

capture bash bin/ledger stats
if [ "$rc" -ne 0 ]; then
  check "stats without argument fails" 0
else
  check "stats without argument fails" 1
fi

if [ -f data/big.tsv ]; then
  # Independent single-pass awk pass over the same validity rule.
  expected_big="$(awk -F '\t' '
    NF != 4 { next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      rows++
      sum += $2
      cnt[$3]++
      if (!have || $2 < min) { min = $2; have = 1 }
      if (!have || $2 > max) { max = $2 }
    }
    END {
      top = "-"
      best = -1
      for (c in cnt) {
        if (cnt[c] > best || (cnt[c] == best && c < top)) { best = cnt[c]; top = c }
      }
      if (rows == 0) { min = 0; max = 0 }
      printf "rows=%d sum=%d min=%s max=%s top=%s\n", rows, sum, min, max, top
    }
  ' data/big.tsv)"

  capture bash bin/ledger stats data/big.tsv
  expect_output "stats big.tsv" 0 "$expected_big"

  # The big file must be handled in a single pass, well inside 5 seconds.
  start_ns="$(date +%s%N 2>/dev/null || echo 0)"
  case "$start_ns" in
    *N*|'') start_ns=0 ;;
  esac
  if [ "$start_ns" -gt 0 ] 2>/dev/null; then
    bash bin/ledger stats data/big.tsv > /dev/null 2>&1
    end_ns="$(date +%s%N 2>/dev/null || echo 0)"
    case "$end_ns" in
      *N*|'') end_ns=0 ;;
    esac
    if [ "$end_ns" -gt 0 ]; then
      elapsed_ms=$(( (end_ns - start_ns) / 1000000 ))
      if [ "$elapsed_ms" -lt 5000 ]; then
        check "stats big.tsv completes in under 5s (${elapsed_ms}ms)" 0
      else
        check "stats big.tsv completes in under 5s (${elapsed_ms}ms)" 1
      fi
    else
      echo "ok: stats big.tsv timing skipped (no nanosecond clock)"
    fi
  else
    echo "ok: stats big.tsv timing skipped (no nanosecond clock)"
  fi
fi

exit "$fail"
