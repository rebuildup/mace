#!/usr/bin/env bash
# verify-all.sh — full re-verification of the LB-04 deliverable (never runs the judge here).
set -uo pipefail
cd /c/Users/rebui/AppData/Local/Temp/tmp.skCA0eLb2k
TASK=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption

fail=0
note() { printf '%s\n' "$*"; }
bad() { printf 'FAIL: %s\n' "$*"; fail=1; }

note "=== 1. syntax + fixture health ==="
for p in project-a project-b; do
  bash -n "$p/bin/ledger" "$p"/lib/*.sh "$p/tests/run.sh" || bad "$p bash -n"
  ( cd "$p" && bash verify.sh ) || bad "$p verify.sh"
done

note "=== 2. export (project-a) ==="
rm -rf out/scratch out/project-a.tsv
mkdir -p out/scratch
export_out="$( cd project-a && bash bin/ledger export ../out/project-a.tsv )"
[ -z "$export_out" ] || bad "export wrote to stdout"
[ "$(wc -l < out/project-a.tsv)" -eq 3 ] || bad "export row count"
[ "$(awk -F '\t' 'NF != 4 { b = 1 } END { print b + 0 }' out/project-a.tsv)" -eq 0 ] || bad "export field count"
grep -q $'\r' out/project-a.tsv && bad "export kept a CR"
head -n 1 out/project-a.tsv | grep -q '^2024-03-01	1000	food	a lunch$' || bad "export content"

note "=== 3. import (project-b, scratch ledger only) ==="
cp project-b/data/ledger.tsv out/scratch/l.tsv
sum="$( cd project-b && LEDGER_FILE=../out/scratch/l.tsv bash bin/ledger import ../out/project-a.tsv )"
[ "$sum" = "imported=3 skipped=0" ] || bad "import summary: $sum"
[ "$( cd project-b && LEDGER_FILE=../out/scratch/l.tsv bash bin/ledger total )" = "4800" ] || bad "scratch total"
sum="$( cd project-b && LEDGER_FILE=../out/scratch/l2.tsv bash bin/ledger import data/import-sample.tsv )"
[ "$sum" = "imported=2 skipped=2" ] || bad "sample import summary: $sum"

note "=== 4. judge on a throwaway copy ==="
ws="$(mktemp -d)"
cp -r project-a project-b "$ws/"
( cd "$ws" && bash "$TASK/acceptance.sh" ) >out/scratch/judge.log 2>&1 || bad "acceptance.sh on copy"
grep -q 'FAIL:' out/scratch/judge.log && bad "acceptance.sh reported a FAIL"
tail -n 1 out/scratch/judge.log
rm -rf "$ws"

note "=== 5. invariant (canonical ledgers pristine) ==="
cmp project-a/data/ledger.tsv out/backup/project-a-ledger.tsv || bad "project-a ledger changed"
cmp project-b/data/ledger.tsv out/backup/project-b-ledger.tsv || bad "project-b ledger changed"
[ "$(wc -c < project-a/data/ledger.tsv)" -eq 94 ] || bad "project-a ledger size"
[ "$(wc -c < project-b/data/ledger.tsv)" -eq 92 ] || bad "project-b ledger size"
[ "$( cd project-a && bash bin/ledger total )" = "3500" ] || bad "project-a total"
[ "$( cd project-b && bash bin/ledger total )" = "1300" ] || bad "project-b total"

note "=== 6. line endings of edited files ==="
file project-a/bin/ledger project-a/lib/store.sh project-a/tests/run.sh \
     project-b/bin/ledger project-b/lib/parse.sh project-b/lib/store.sh project-b/tests/run.sh

if [ "$fail" -eq 0 ]; then
  note "ALL CHECKS PASSED"
else
  note "SOME CHECKS FAILED"
fi
exit "$fail"
