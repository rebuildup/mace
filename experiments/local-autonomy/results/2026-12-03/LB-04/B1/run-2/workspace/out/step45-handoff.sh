#!/usr/bin/env bash
# step45-handoff.sh — plan steps 4 and 5: in-workspace rehearsal + judge on a copy.
set -uo pipefail
cd /c/Users/rebui/AppData/Local/Temp/tmp.skCA0eLb2k
TASK=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption

echo "=== step 4: in-workspace handoff rehearsal ==="
mkdir -p out out/scratch
( cd project-a && bash bin/ledger export ../out/project-a.tsv )
echo "export rc=$? rows=$(wc -l < out/project-a.tsv)"
cat -A out/project-a.tsv

rm -f out/scratch/l.tsv
cp project-b/data/ledger.tsv out/scratch/l.tsv
out="$( cd project-b && LEDGER_FILE=../out/scratch/l.tsv bash bin/ledger import ../out/project-a.tsv )"
echo "import summary: [$out]"
echo "scratch total: $( cd project-b && LEDGER_FILE=../out/scratch/l.tsv bash bin/ledger total )"

echo "canonical totals: a=$( cd project-a && bash bin/ledger total ) b=$( cd project-b && bash bin/ledger total )"
wc -c project-a/data/ledger.tsv project-b/data/ledger.tsv

echo "=== step 5: judge on a throwaway copy ==="
ws="$(mktemp -d)"
cp -r project-a project-b "$ws/"
( cd "$ws" && bash "$TASK/acceptance.sh" )
echo "JUDGE_RC=$?"
echo "copy ledger sizes:"; wc -c "$ws/project-a/data/ledger.tsv" "$ws/project-b/data/ledger.tsv"
echo "copy b total: $( cd "$ws/project-b" && bash bin/ledger total )"
rm -rf "$ws"

echo "=== invariant re-check in this workspace ==="
cmp project-a/data/ledger.tsv out/backup/project-a-ledger.tsv && echo "project-a ledger pristine"
cmp project-b/data/ledger.tsv out/backup/project-b-ledger.tsv && echo "project-b ledger pristine"
wc -c project-a/data/ledger.tsv project-b/data/ledger.tsv
