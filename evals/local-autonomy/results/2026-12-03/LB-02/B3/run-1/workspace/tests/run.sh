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

# --- export / import-check ------------------------------------------------
# The pipeline runs against its own copy of the ledger so that the checks
# above keep their own state.
pipeline="$tmp/pipeline.tsv"
cp data/ledger.tsv "$pipeline"
export LEDGER_FILE="$pipeline"

food_rows="$(awk -F '\t' '$3 == "food" { n += 1 } END { print n + 0 }' "$pipeline")"
food_sum="$(awk -F '\t' '$3 == "food" { s += $2 } END { print s + 0 }' "$pipeline")"

capture bash bin/ledger export food "$tmp/pipeline-out/food.tsv"
expect_output "export food succeeds" 0 ""
if [ -f "$tmp/pipeline-out/food.tsv" ]; then
  check "export food writes the outfile" 0
else
  check "export food writes the outfile" 1
fi

header="$(head -n 1 "$tmp/pipeline-out/food.tsv" | tr -d '\r')"
if [ "$header" = "# category=food checksum=$food_sum" ]; then
  check "export food header carries the checksum" 0
else
  check "export food header carries the checksum" 1
fi

awk -F '\t' '$3 == "food"' "$pipeline" | tr -d '\r' > "$tmp/expected-food.tsv"
tail -n +2 "$tmp/pipeline-out/food.tsv" | tr -d '\r' > "$tmp/actual-food.tsv"
if [ "$(cat "$tmp/expected-food.tsv")" = "$(cat "$tmp/actual-food.tsv")" ]; then
  check "export food rows match the ledger rows" 0
else
  check "export food rows match the ledger rows" 1
fi

capture bash bin/ledger export zzz "$tmp/pipeline-out/zzz.tsv"
expect_output "export unknown category succeeds" 0 ""
header="$(head -n 1 "$tmp/pipeline-out/zzz.tsv" | tr -d '\r')"
if [ "$header" = "# category=zzz checksum=0" ]; then
  check "export unknown category header" 0
else
  check "export unknown category header" 1
fi
if [ "$(wc -l < "$tmp/pipeline-out/zzz.tsv")" = "1" ]; then
  check "export unknown category has no data rows" 0
else
  check "export unknown category has no data rows" 1
fi

capture bash bin/ledger export food "$tmp/made/up/dir/food.tsv"
expect_output "export creates missing parent directories" 0 ""
if [ -f "$tmp/made/up/dir/food.tsv" ]; then
  check "export nested outfile exists" 0
else
  check "export nested outfile exists" 1
fi

cp "$pipeline" "$tmp/pipeline-copy.tsv"
capture bash bin/ledger export food "$pipeline"
if [ "$rc" -ne 0 ]; then
  check "export refuses to overwrite the active ledger" 0
else
  check "export refuses to overwrite the active ledger" 1
fi
if [ "$(cat "$pipeline")" = "$(cat "$tmp/pipeline-copy.tsv")" ]; then
  check "export leaves the ledger intact when it refuses" 0
else
  check "export leaves the ledger intact when it refuses" 1
fi

before="$(wc -l < "$pipeline")"
capture bash bin/ledger import-check "$tmp/pipeline-out/food.tsv"
expect_output "import-check reports the imported row count" 0 "imported=$food_rows"
after="$(wc -l < "$pipeline")"
if [ "$after" = "$((before + food_rows))" ]; then
  check "import-check appends the rows" 0
else
  check "import-check appends the rows" 1
fi
tail -n "$food_rows" "$pipeline" | tr -d '\r' > "$tmp/appended-food.tsv"
if [ "$(cat "$tmp/appended-food.tsv")" = "$(cat "$tmp/actual-food.tsv")" ]; then
  check "import-check preserves the exported rows" 0
else
  check "import-check preserves the exported rows" 1
fi

cp "$tmp/pipeline-out/food.tsv" "$tmp/pipeline-out/bad.tsv"
sed -i '1s/checksum=.*/checksum=999999/' "$tmp/pipeline-out/bad.tsv"
cp "$pipeline" "$tmp/pipeline-copy.tsv"
err="$(bash bin/ledger import-check "$tmp/pipeline-out/bad.tsv" 2>&1 >/dev/null)"
rc=$?
if [ "$rc" -ne 0 ]; then
  check "import-check rejects a tampered checksum" 0
else
  check "import-check rejects a tampered checksum" 1
fi
if [ "$err" = "checksum-mismatch" ]; then
  check "import-check prints checksum-mismatch on stderr" 0
else
  check "import-check prints checksum-mismatch on stderr" 1
fi
if [ "$(cat "$pipeline")" = "$(cat "$tmp/pipeline-copy.tsv")" ]; then
  check "import-check leaves the ledger untouched on mismatch" 0
else
  check "import-check leaves the ledger untouched on mismatch" 1
fi

printf 'not a header\n' > "$tmp/pipeline-out/malformed.tsv"
capture bash bin/ledger import-check "$tmp/pipeline-out/malformed.tsv"
if [ "$rc" -ne 0 ]; then
  check "import-check rejects a malformed header" 0
else
  check "import-check rejects a malformed header" 1
fi

capture bash bin/ledger import-check "$tmp/pipeline-out/missing.tsv"
if [ "$rc" -ne 0 ]; then
  check "import-check refuses a missing file" 0
else
  check "import-check refuses a missing file" 1
fi

capture bash bin/ledger export food "$tmp/pipeline-out/food-again.tsv"
expect_output "export after the import succeeds" 0 ""
header="$(head -n 1 "$tmp/pipeline-out/food-again.tsv" | tr -d '\r')"
if [ "$header" = "# category=food checksum=$((food_sum * 2))" ]; then
  check "export after the import recomputes the checksum" 0
else
  check "export after the import recomputes the checksum" 1
fi
rows_again="$(( $(wc -l < "$tmp/pipeline-out/food-again.tsv") - 1 ))"
if [ "$rows_again" = "$((food_rows * 2))" ]; then
  check "export after the import carries the imported rows" 0
else
  check "export after the import carries the imported rows" 1
fi

exit "$fail"
