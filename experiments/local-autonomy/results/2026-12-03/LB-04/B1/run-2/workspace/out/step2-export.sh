#!/usr/bin/env bash
# step2-export.sh — plan step 2: project-a export implementation check.
set -euo pipefail
cd /c/Users/rebui/AppData/Local/Temp/tmp.skCA0eLb2k

echo "--- line endings ---"
file project-a/bin/ledger project-a/lib/store.sh

echo "--- bash -n ---"
bash -n project-a/bin/ledger project-a/lib/parse.sh project-a/lib/calc.sh project-a/lib/store.sh project-a/tests/run.sh

echo "--- verify project-a ---"
( cd project-a && bash verify.sh )

echo "--- export ---"
rm -rf out/scratch
mkdir -p out/scratch
( cd project-a && bash bin/ledger export ../out/scratch/project-a.tsv )
echo "export rc=$?"
echo "rows: $(wc -l < out/scratch/project-a.tsv)"
echo "content:"
cat -A out/scratch/project-a.tsv

echo "--- export into a fresh nested dir (mkdir -p parent) ---"
( cd project-a && bash bin/ledger export ../out/scratch/deep/nested/a.tsv )
echo "rows: $(wc -l < out/scratch/deep/nested/a.tsv)"

echo "--- export honours LEDGER_FILE ---"
( cd project-a && LEDGER_FILE=../out/scratch/alt-ledger.tsv bash bin/ledger export ../out/scratch/alt.tsv )
echo "alt rows: $(wc -l < out/scratch/alt.tsv)"

echo "--- export with no argument (expect usage + rc 2) ---"
set +e
( cd project-a && bash bin/ledger export ) >out/scratch/usage.out 2>out/scratch/usage.err
echo "rc=$?"
echo "stdout bytes: $(wc -c < out/scratch/usage.out)"
echo "stderr bytes: $(wc -c < out/scratch/usage.err)"

echo "--- invariant check ---"
wc -c project-a/data/ledger.tsv project-b/data/ledger.tsv
printf 'a total: %s\n' "$( cd project-a && bash bin/ledger total )"
