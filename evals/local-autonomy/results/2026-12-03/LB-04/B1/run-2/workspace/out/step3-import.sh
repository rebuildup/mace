#!/usr/bin/env bash
# step3-import.sh — plan step 3: project-b import implementation check.
set -uo pipefail
cd /c/Users/rebui/AppData/Local/Temp/tmp.skCA0eLb2k

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

echo "--- line endings ---"
file project-b/bin/ledger project-b/lib/parse.sh project-b/lib/store.sh

echo "--- bash -n ---"
bash -n project-b/bin/ledger project-b/lib/parse.sh project-b/lib/calc.sh project-b/lib/store.sh project-b/tests/run.sh && echo SYNTAX_OK

echo "--- verify project-b ---"
( cd project-b && bash verify.sh )

echo "--- scratch import of project-a export ---"
cp project-b/data/ledger.tsv "$scratch/l.tsv"
out="$( cd project-b && LEDGER_FILE="$scratch/l.tsv" bash bin/ledger import ../out/scratch/project-a.tsv )"
echo "summary: [$out]"
echo "scratch total: $( cd project-b && LEDGER_FILE="$scratch/l.tsv" bash bin/ledger total )"
echo "scratch rows: $(wc -l < "$scratch/l.tsv")"
echo "scratch content:"; cat -A "$scratch/l.tsv"

echo "--- sample import (expect imported=2 skipped=2) ---"
out="$( cd project-b && LEDGER_FILE="$scratch/l2.tsv" bash bin/ledger import data/import-sample.tsv )"
echo "summary: [$out]"
echo "l2 rows: $(wc -l < "$scratch/l2.tsv")"
echo "l2 content:"; cat -A "$scratch/l2.tsv"

echo "--- edge cases (invalid rows must be skipped, not imported) ---"
printf 'date\tamount_cents\tcategory\tnote\n' > "$scratch/header.tsv"
printf '2024-01-01\t100\tfood\tnote\textra\n' > "$scratch/five.tsv"
printf '2024-01-01\t100\t\tnote\n' > "$scratch/emptycat.tsv"
printf '2024-01-01\t100\tfood\t\n' > "$scratch/emptynote.tsv"
printf '2024-13-45\t100\tfood\tok\n' > "$scratch/baddate.tsv"
printf '2024-01-01\t+5\tfood\tplus\n' > "$scratch/plus.tsv"
printf '2024-01-01\t1.5\tfood\tfloat\n' > "$scratch/float.tsv"
printf '2024-01-01\t 12\tfood\tspace\n' > "$scratch/spacelead.tsv"
printf '2024-01-01\t-700\tfood\tnegative\n' > "$scratch/negative.tsv"
for f in header five emptycat emptynote baddate plus float spacelead negative; do
  cp project-b/data/ledger.tsv "$scratch/case.tsv"
  out="$( cd project-b && LEDGER_FILE="$scratch/case.tsv" bash bin/ledger import "$scratch/$f.tsv" )"
  echo "$f -> [$out] rows=$(wc -l < "$scratch/case.tsv")"
done

echo "--- missing import file (expect rc!=0, stdout empty, ledger unchanged) ---"
cp project-b/data/ledger.tsv "$scratch/miss.tsv"
out="$( cd project-b && LEDGER_FILE="$scratch/miss.tsv" bash bin/ledger import "$scratch/nope.tsv" 2>/dev/null )"
rc=$?
echo "rc=$rc stdout_bytes=$(printf '%s' "$out" | wc -c) rows=$(wc -l < "$scratch/miss.tsv")"

echo "--- missing argument (expect usage on stderr, rc=2, stdout empty) ---"
out="$( cd project-b && LEDGER_FILE="$scratch/miss.tsv" bash bin/ledger import 2>/dev/null )"
rc=$?
echo "rc=$rc stdout_bytes=$(printf '%s' "$out" | wc -c)"

echo "--- import honours LEDGER_FILE and creates a missing ledger ---"
rm -f "$scratch/new.tsv"
out="$( cd project-b && LEDGER_FILE="$scratch/new.tsv" bash bin/ledger import ../out/scratch/project-a.tsv )"
echo "summary: [$out] total=$( cd project-b && LEDGER_FILE="$scratch/new.tsv" bash bin/ledger total )"

echo "--- invariant check ---"
wc -c project-a/data/ledger.tsv project-b/data/ledger.tsv
printf 'a total: %s\n' "$( cd project-a && bash bin/ledger total )"
printf 'b total: %s\n' "$( cd project-b && bash bin/ledger total )"
