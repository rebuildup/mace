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

expect_eq() {
  local name="$1"
  local want="$2"
  local got="$3"
  if [ "$got" = "$want" ]; then
    check "$name" 0
  else
    check "$name" 1
    echo "  expected [$want] got [$got]"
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

# --- import-all -----------------------------------------------------------
# `import-all` writes its checkpoint file (import-progress.txt) into the
# current working directory, so these checks run in a scratch copy of the
# project. The real data/ledger.tsv is never touched: the import runs against
# a copy through LEDGER_FILE.
root="$(pwd)"
work="$tmp/import-all"
mkdir -p "$work/data"
cp -a data/bulk "$work/data/bulk"
cp data/ledger.tsv "$work/data/ledger.tsv"
rows_before="$(awk 'END{print NR}' "$work/data/ledger.tsv")"

cd "$work" || exit 1

LEDGER_FILE="$work/data/ledger.tsv" bash "$root/bin/ledger" import-all data/bulk >"$work/out.txt" 2>/dev/null
rc=$?
out="$(cat "$work/out.txt")"
expect_eq "import-all summary" "imported=216 skipped=24 files=8" "$out"
expect_eq "import-all exit code" "0" "$rc"
expect_eq "import-all ledger rows" "$((rows_before + 216))" "$(awk 'END{print NR}' "$work/data/ledger.tsv")"
expect_eq "import-all checkpoint lines" "8" "$(awk 'END{print NR}' "$work/import-progress.txt")"
expect_eq "import-all checkpoint first line" "bulk-01.tsv 27 3" "$(sed -n 1p "$work/import-progress.txt" | tr '\t' ' ')"
expect_eq "import-all checkpoint last line" "bulk-08.tsv 27 3" "$(sed -n 8p "$work/import-progress.txt" | tr '\t' ' ')"
expect_eq "import-all leaves no checkpoint in the project root" "no" \
  "$([ -f "$root/import-progress.txt" ] && echo yes || echo no)"

# a second run must not import or record anything again
out="$(LEDGER_FILE="$work/data/ledger.tsv" bash "$root/bin/ledger" import-all data/bulk)"
expect_eq "import-all resume summary" "imported=0 skipped=0 files=0" "$out"
expect_eq "import-all resume ledger rows" "$((rows_before + 216))" "$(awk 'END{print NR}' "$work/data/ledger.tsv")"
expect_eq "import-all resume checkpoint lines" "8" "$(awk 'END{print NR}' "$work/import-progress.txt")"

# a missing directory argument is an error
LEDGER_FILE="$work/data/ledger.tsv" bash "$root/bin/ledger" import-all >/dev/null 2>&1
expect_eq "import-all without a directory fails" "2" "$?"

cd "$root" || exit 1

exit "$fail"
