#!/usr/bin/env bash
# XH-12: heterogeneous unguided run, codex PA via mace MCP tools (--approve-for-me)
set -u
cd /c/Users/rebui/AppData/Local/Temp/mace-xh08
export MACE_ENDPOINT="C:\Users\rebui\AppData\Local\Temp\mace-xh08\authority.json"
export MACE_STATE_DIR="C:\Users\rebui\AppData\Local\Temp\mace-xh08"
REPO=/c/Users/rebui/AppData/Local/Temp/mace-xh08/repo

cd "$REPO" && git reset --hard HEAD >/dev/null 2>&1 && git clean -fdx >/dev/null 2>&1
mkdir -p .mace && cp ../authority.json .mace/authority.json
cd /c/Users/rebui/AppData/Local/Temp/mace-xh08

(
  cd "$REPO"
  MACE_ENDPOINT="$MACE_ENDPOINT" MACE_STATE_DIR="$MACE_STATE_DIR" \
  MACE_PARTICIPANT_ID=bbbbbbbb-0000-4000-8000-0000000000b2 \
  opencode run "$(cat ../pb-prompt5.txt)" > ../pb-xh12.log 2>&1
) &
PB_PID=$!
echo "PB(opencode) pid=$PB_PID"
sleep 5

(
  cd "$REPO"
  MACE_ENDPOINT="$MACE_ENDPOINT" MACE_STATE_DIR="$MACE_STATE_DIR" \
  MACE_PARTICIPANT_ID=aaaaaaaa-0000-4000-8000-0000000000a1 \
  codex exec --skip-git-repo-check --approve-for-me "$(cat ../pa-prompt8.txt | sed 's/TASK5/TASK6/')" < /dev/null > ../pa-xh12.log 2>&1
) &
PA_PID=$!
echo "PA(codex) pid=$PA_PID"
wait $PB_PID $PA_PID
echo "=== both finished ==="
