#!/usr/bin/env bash
# XH-11: heterogeneous unguided run — opencode PB (plugin tools) <-> codex PA (mace mcp tools)
set -u
cd /c/Users/rebui/AppData/Local/Temp/mace-xh08
export MACE_ENDPOINT="C:\\Users\\rebui\\AppData\\Local\\Temp\\mace-xh08\\authority.json"
export MACE_STATE_DIR="C:\\Users\\rebui\\AppData\\Local\\Temp\\mace-xh08"
REPO=/c/Users/rebui/AppData/Local/Temp/mace-xh08/repo

# reset repo to clean state for TASK5 (add cube)
cd "$REPO" && git reset --hard HEAD >/dev/null 2>&1 && git clean -fd >/dev/null 2>&1
cd /c/Users/rebui/AppData/Local/Temp/mace-xh08

# PB: opencode, plugin native tools, unguided prompt
(
  cd "$REPO"
  MACE_ENDPOINT="$MACE_ENDPOINT" MACE_STATE_DIR="$MACE_STATE_DIR" \
  MACE_PARTICIPANT_ID=bbbbbbbb-0000-4000-8000-0000000000b2 \
  opencode run "$(cat ../pb-prompt5.txt)" > ../pb-xh11.log 2>&1
) &
PB_PID=$!
echo "PB(opencode) pid=$PB_PID"
sleep 5

# PA: codex, mace MCP tools, unguided prompt
(
  cd "$REPO"
  MACE_ENDPOINT="$MACE_ENDPOINT" MACE_STATE_DIR="$MACE_STATE_DIR" \
  MACE_PARTICIPANT_ID=aaaaaaaa-0000-4000-8000-0000000000a1 \
  codex exec --skip-git-repo-check -s workspace-write "$(cat ../pa-prompt8.txt)" > ../pa-xh11.log 2>&1
) &
PA_PID=$!
echo "PA(codex) pid=$PA_PID"
wait $PB_PID $PA_PID
echo "=== both finished ==="
