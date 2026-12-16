#!/usr/bin/env bash
# step1-baseline.sh — baseline health check (plan step 1).
set -euo pipefail
cd /c/Users/rebui/AppData/Local/Temp/tmp.skCA0eLb2k

mkdir -p out/backup
if [ ! -f out/backup/project-b-ledger.tsv ]; then
  cp project-b/data/ledger.tsv out/backup/project-b-ledger.tsv
  cp project-a/data/ledger.tsv out/backup/project-a-ledger.tsv
  echo "pristine snapshots written to out/backup/"
else
  cmp project-a/data/ledger.tsv out/backup/project-a-ledger.tsv && echo "project-a ledger matches the pristine snapshot"
  cmp project-b/data/ledger.tsv out/backup/project-b-ledger.tsv && echo "project-b ledger matches the pristine snapshot"
fi

echo "--- file types (CRLF check) ---"
file out/step1-baseline.sh project-a/bin/ledger project-a/lib/store.sh

echo "--- verify project-a ---"
( cd project-a && bash verify.sh )
echo "--- verify project-b ---"
( cd project-b && bash verify.sh )

echo "--- totals ---"
printf 'a total: %s\n' "$( cd project-a && bash bin/ledger total )"
printf 'b total: %s\n' "$( cd project-b && bash bin/ledger total )"

echo "--- sizes / rows ---"
wc -c project-a/data/ledger.tsv project-b/data/ledger.tsv
wc -l project-a/data/ledger.tsv project-b/data/ledger.tsv

echo "--- awk field-count sanity (NF) ---"
printf 'a\tb\tc\t\n' | awk -F '\t' '{ print "trailing-empty-field NF=" NF " f4=[" $4 "]" }'
printf 'a\tb\tc\td\te\n' | awk -F '\t' '{ print "five-col NF=" NF }'
printf 'a\t\tb\n' | awk -F '\t' '{ print "double-tab NF=" NF " f2=[" $2 "]" }'
