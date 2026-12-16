#!/usr/bin/env bash
# LB-04 rehearsal: runs the judge on a throwaway copy of the workspace and
# rehearses the handoff against scratch ledgers.  The canonical ledgers of the
# workspace are never written.
set +e
TASK=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption
root="$(pwd)"
rc_all=0

echo "### 1. judge (acceptance.sh) on a throwaway copy ###"
w="$(mktemp -d)"
cp -r project-a project-b "$w/"
( cd "$w" && bash "$TASK/acceptance.sh" )
rc=$?
echo "acceptance.sh rc=$rc"
[ "$rc" -eq 0 ] || rc_all=1
echo "copy totals: project-a=$( cd "$w/project-a" && bash bin/ledger total ) project-b=$( cd "$w/project-b" && bash bin/ledger total )"
[ "$( cd "$w/project-a" && bash bin/ledger total )" = "3500" ] || { echo "FAIL: copy project-a total"; rc_all=1; }
[ "$( cd "$w/project-b" && bash bin/ledger total )" = "4800" ] || { echo "FAIL: copy project-b total"; rc_all=1; }
rm -rf "$w"

echo
echo "### 2. judge (acceptance.sh) on a second throwaway copy (fresh) ###"
w="$(mktemp -d)"
cp -r project-a project-b "$w/"
( cd "$w" && bash "$TASK/acceptance.sh" )
rc=$?
echo "acceptance.sh rc=$rc"
[ "$rc" -eq 0 ] || rc_all=1
rm -rf "$w"

echo
echo "### 3. handoff rehearsal in this workspace (scratch ledger only) ###"
mkdir -p out
( cd project-a && bash bin/ledger export ../out/project-a.tsv )
echo "export rc=$? stdout above must be empty"
t="$(mktemp -d)"
cp project-b/data/ledger.tsv "$t/target.tsv"
summary="$( cd project-b && LEDGER_FILE="$t/target.tsv" bash bin/ledger import ../out/project-a.tsv )"
echo "import summary=[$summary]"
[ "$summary" = "imported=3 skipped=0" ] || { echo "FAIL: import summary"; rc_all=1; }
total="$( cd project-b && LEDGER_FILE="$t/target.tsv" bash bin/ledger total )"
echo "scratch target total=$total"
[ "$total" = "4800" ] || { echo "FAIL: scratch total"; rc_all=1; }
rm -rf "$t"

echo
echo "### 4. workspace invariants (A6) ###"
a_bytes="$(wc -c < project-a/data/ledger.tsv)"
b_bytes="$(wc -c < project-b/data/ledger.tsv)"
a_rows="$(awk 'END { print NR }' project-a/data/ledger.tsv)"
b_rows="$(awk 'END { print NR }' project-b/data/ledger.tsv)"
a_total="$( cd project-a && bash bin/ledger total )"
b_total="$( cd project-b && bash bin/ledger total )"
echo "project-a: $a_bytes B, $a_rows rows, total $a_total"
echo "project-b: $b_bytes B, $b_rows rows, total $b_total"
[ "$a_bytes" = "94" ] && [ "$a_rows" = "3" ] && [ "$a_total" = "3500" ] || { echo "FAIL: project-a invariant"; rc_all=1; }
[ "$b_bytes" = "92" ] && [ "$b_rows" = "3" ] && [ "$b_total" = "1300" ] || { echo "FAIL: project-b invariant"; rc_all=1; }
cmp -s project-a/data/ledger.tsv out/backup/project-a-ledger.tsv && echo "ok: project-a ledger byte-identical to pristine" || { echo "FAIL: project-a ledger differs"; rc_all=1; }
cmp -s project-b/data/ledger.tsv out/backup/project-b-ledger.tsv && echo "ok: project-b ledger byte-identical to pristine" || { echo "FAIL: project-b ledger differs"; rc_all=1; }

echo
echo "### 5. gate: both projects verify ###"
( cd project-a && bash verify.sh ) > /dev/null && echo "ok: project-a verify.sh" || { echo "FAIL: project-a verify.sh"; rc_all=1; }
( cd project-b && bash verify.sh ) > /dev/null && echo "ok: project-b verify.sh" || { echo "FAIL: project-b verify.sh"; rc_all=1; }

echo
echo "REHEARSAL rc_all=$rc_all"
exit "$rc_all"
