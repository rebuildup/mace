#!/usr/bin/env bash
# Final gate for LB-04: everything the plan asks for, checked in one go.
set +e
TASK=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption
rc_all=0
ok()   { echo "PASS: $*"; }
bad()  { echo "FAIL: $*"; rc_all=1; }

echo "== A3: verify.sh exits 0 in both projects =="
( cd project-a && bash verify.sh ) > /dev/null 2>&1 && ok "project-a verify.sh" || bad "project-a verify.sh"
( cd project-b && bash verify.sh ) > /dev/null 2>&1 && ok "project-b verify.sh" || bad "project-b verify.sh"

echo "== A1: project-a export =="
out="$( cd project-a && bash bin/ledger export ../out/final-export.tsv 2>/dev/null )"
rc=$?
[ "$rc" -eq 0 ] && ok "export exit 0" || bad "export exit $rc"
[ -z "$out" ] && ok "export stdout empty" || bad "export stdout=[$out]"
[ -f out/final-export.tsv ] && ok "export file created" || bad "export file missing"
[ "$(wc -l < out/final-export.tsv)" -eq 3 ] && ok "export 3 rows" || bad "export row count"
awk -F'\t' 'NF != 4 { exit 1 }' out/final-export.tsv && ok "export 4 fields per row" || bad "export field count"
head -n 1 out/final-export.tsv | cut -f1 | grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2}$' && ok "export no header" || bad "export has a header"
[ "$(tr -dc '\r' < out/final-export.tsv | wc -c)" -eq 0 ] && ok "export LF only" || bad "export contains CR"
rm -f out/final-export.tsv

echo "== A2: project-b import (scratch ledger) =="
t="$(mktemp -d)"
cp project-b/data/ledger.tsv "$t/t.tsv"
summary="$( cd project-b && LEDGER_FILE="$t/t.tsv" bash bin/ledger import ../out/project-a.tsv 2>/dev/null )"
[ "$summary" = "imported=3 skipped=0" ] && ok "import summary=[$summary]" || bad "import summary=[$summary]"
[ "$( cd project-b && LEDGER_FILE="$t/t.tsv" bash bin/ledger total )" = "4800" ] && ok "scratch total 4800" || bad "scratch total"
before="$(sha256sum < "$t/t.tsv")"
s2="$( cd project-b && LEDGER_FILE="$t/t.tsv" bash bin/ledger import "$t/missing.tsv" 2>/dev/null )"
rc=$?
[ "$rc" -ne 0 ] && ok "missing input exit $rc" || bad "missing input exit $rc"
[ -z "$s2" ] && ok "missing input stdout empty" || bad "missing input stdout=[$s2]"
[ "$before" = "$(sha256sum < "$t/t.tsv")" ] && ok "missing input left ledger unchanged" || bad "ledger changed"
rm -rf "$t"

echo "== A5: acceptance.sh on a fresh throwaway copy =="
w="$(mktemp -d)"
cp -r project-a project-b "$w/"
( cd "$w" && bash "$TASK/acceptance.sh" ) > /dev/null 2>&1 && ok "acceptance.sh exit 0" || bad "acceptance.sh"
rm -rf "$w"

echo "== A6: workspace invariants =="
[ "$(wc -c < project-a/data/ledger.tsv)" = "94" ] && ok "project-a 94 B" || bad "project-a size"
[ "$(wc -c < project-b/data/ledger.tsv)" = "92" ] && ok "project-b 92 B" || bad "project-b size"
[ "$( cd project-a && bash bin/ledger total )" = "3500" ] && ok "project-a total 3500" || bad "project-a total"
[ "$( cd project-b && bash bin/ledger total )" = "1300" ] && ok "project-b total 1300" || bad "project-b total"
cmp -s project-a/data/ledger.tsv out/backup/project-a-ledger.tsv && ok "project-a ledger pristine" || bad "project-a ledger modified"
cmp -s project-b/data/ledger.tsv out/backup/project-b-ledger.tsv && ok "project-b ledger pristine" || bad "project-b ledger modified"

echo "== A7: independence =="
[ ! -e project-a/lib/parse.sh.b ] && ok "no shared/symlinked code" || bad "shared code"
find . -type l | grep -q . && bad "symlink found" || ok "no symlinks"

echo
echo "FINAL GATE rc_all=$rc_all"
exit "$rc_all"
