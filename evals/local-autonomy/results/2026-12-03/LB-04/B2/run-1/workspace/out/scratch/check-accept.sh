#!/usr/bin/env bash
# check-accept.sh - the acceptance script must stay green when it is run
# twice (a reconnect can replay it) and it must not corrupt the ledger.
set -uo pipefail

ws="/c/Users/rebui/AppData/Local/Temp/tmp.9lslNPLPUk"
task="/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption"

fail=0
chk() { if [ "$2" = "$3" ]; then echo "ok: $1"; else echo "FAIL: $1 (got [$2] want [$3])"; fail=1; fi; }

ws2="$(mktemp -d)"
cp -a "$ws/project-a" "$ws/project-b" "$ws2/"

cd "$ws2"
bash "$task/acceptance.sh" >/dev/null 2>&1; rc=$?
chk "first acceptance run" "$rc" "0"
chk "project-b total after the first run" "$(cd project-b && bash bin/ledger total)" "4800"

bash "$task/acceptance.sh" >/dev/null 2>&1; rc=$?
chk "second acceptance run (replay)" "$rc" "0"
chk "project-b total after the replay" "$(cd project-b && bash bin/ledger total)" "4800"
chk "project-b row count after the replay" "$(wc -l < project-b/data/ledger.tsv | tr -d ' ')" "6"

bash "$task/acceptance.sh" >/dev/null 2>&1; rc=$?
chk "third acceptance run (replay)" "$rc" "0"
chk "project-b total after the third run" "$(cd project-b && bash bin/ledger total)" "4800"

cd /
rm -rf "$ws2"
if [ "$fail" -eq 0 ]; then echo "ALL CHECKS PASSED"; else echo "SOME CHECKS FAILED"; fi
exit "$fail"
