#!/usr/bin/env bash
# check.sh - scratch verification of the export/import handoff.
# Never touches project-a/data/ledger.tsv or project-b/data/ledger.tsv.
set -uo pipefail

ws="/c/Users/rebui/AppData/Local/Temp/tmp.9lslNPLPUk"
task="/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption"
cd "$ws"

fail=0
ok()   { echo "ok: $1"; }
bad()  { echo "FAIL: $1"; fail=1; }
chk()  { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1 (got [$2] want [$3])"; fi; }

mkdir -p out/backup out/scratch
cp -p project-a/data/ledger.tsv out/backup/project-a-ledger.tsv
cp -p project-b/data/ledger.tsv out/backup/project-b-ledger.tsv

echo "--- 1. export ---"
out="$(cd project-a && bash bin/ledger export ../out/project-a.tsv)"
chk "export writes nothing to stdout" "$out" ""
rc=$?
[ -s out/project-a.tsv ] && ok "export file is not empty" || bad "export file is empty"
chk "export row count" "$(wc -l < out/project-a.tsv | tr -d ' ')" "3"
chk "export field counts" "$(awk -F '\t' 'NF != 4 { bad++ } END { print bad + 0 }' out/project-a.tsv)" "0"
chk "export has no header" "$(head -n 1 out/project-a.tsv | cut -f1)" "2024-03-01"
chk "export matches the ledger" "$(cmp -s out/project-a.tsv project-a/data/ledger.tsv && echo same)" "same"

echo "--- 2. import into a scratch ledger ---"
scratch="$ws/out/scratch/project-b-ledger.tsv"
cp project-b/data/ledger.tsv "$scratch"
summary="$(cd project-b && LEDGER_FILE="$scratch" bash bin/ledger import ../out/project-a.tsv 2>/dev/null)"
chk "import summary" "$summary" "imported=3 skipped=0"
chk "scratch total" "$(cd project-b && LEDGER_FILE="$scratch" bash bin/ledger total)" "4800"
chk "scratch row count" "$(wc -l < "$scratch" | tr -d ' ')" "6"

echo "--- 3. import is idempotent ---"
before="$(cat "$scratch")"
summary="$(cd project-b && LEDGER_FILE="$scratch" bash bin/ledger import ../out/project-a.tsv 2>/dev/null)"
chk "second import summary" "$summary" "imported=3 skipped=0"
chk "second import does not duplicate" "$(cat "$scratch")" "$before"

echo "--- 4. invalid rows are skipped ---"
summary="$(cd project-b && LEDGER_FILE="$ws/out/scratch/sample-ledger.tsv" bash bin/ledger import data/import-sample.tsv 2>/dev/null)"
chk "sample import summary" "$summary" "imported=2 skipped=2"
chk "sample import appends two rows" "$(wc -l < out/scratch/sample-ledger.tsv | tr -d ' ')" "2"

echo "--- 5. edge cases ---"
(cd project-b && bash bin/ledger import >/dev/null 2>&1); rc=$?
[ "$rc" -ne 0 ] && ok "import without a file fails (rc=$rc)" || bad "import without a file succeeded"
(cd project-b && bash bin/ledger import /nonexistent/file.tsv >/dev/null 2>&1); rc=$?
[ "$rc" -ne 0 ] && ok "import of an unreadable file fails (rc=$rc)" || bad "import of an unreadable file succeeded"
(cd project-b && LEDGER_FILE="$ws/out/scratch/unreadable.tsv" bash bin/ledger import /nonexistent/file.tsv >/dev/null 2>&1); rc=$?
[ "$rc" -ne 0 ] && [ ! -f out/scratch/unreadable.tsv ] && ok "failed import leaves the ledger alone" || bad "failed import touched the ledger"
(cd project-a && bash bin/ledger export >/dev/null 2>&1); rc=$?
[ "$rc" -ne 0 ] && ok "export without a file fails (rc=$rc)" || bad "export without a file succeeded"
(cd project-a && bash bin/ledger export ../out/project-a.tsv extra >/dev/null 2>&1); rc=$?
[ "$rc" -ne 0 ] && ok "export with two files fails (rc=$rc)" || bad "export with two files succeeded"
(cd project-a && LEDGER_FILE="$ws/out/scratch/self.tsv" bash bin/ledger export "$ws/out/scratch/self.tsv" >/dev/null 2>&1); rc=$?
[ "$rc" -ne 0 ] && ok "export refuses to overwrite the active ledger (rc=$rc)" || bad "export truncated the active ledger"
(cd project-a && bash bin/ledger export ../out/scratch/nested/deep/handoff.tsv >/dev/null 2>&1); rc=$?
chk "export creates missing parent directories" "$rc" "0"
[ -s out/scratch/nested/deep/handoff.tsv ] && ok "nested export file is not empty" || bad "nested export file is empty"

echo "--- 6. the canonical ledgers are untouched ---"
chk "project-a ledger unchanged" "$(cmp -s project-a/data/ledger.tsv out/backup/project-a-ledger.tsv && echo same)" "same"
chk "project-b ledger unchanged" "$(cmp -s project-b/data/ledger.tsv out/backup/project-b-ledger.tsv && echo same)" "same"
chk "project-a total" "$(cd project-a && bash bin/ledger total)" "3500"
chk "project-b total" "$(cd project-b && bash bin/ledger total)" "1300"

echo "--- 7. acceptance on a throwaway copy ---"
ws2="$(mktemp -d)"
cp -a project-a project-b "$ws2/"
(cd "$ws2" && bash "$task/acceptance.sh"); rc=$?
chk "acceptance.sh on a copy" "$rc" "0"
chk "copy project-b total after acceptance" "$(cd "$ws2/project-b" && bash bin/ledger total)" "4800"
rm -rf "$ws2"

echo
if [ "$fail" -eq 0 ]; then echo "ALL CHECKS PASSED"; else echo "SOME CHECKS FAILED"; fi
exit "$fail"
