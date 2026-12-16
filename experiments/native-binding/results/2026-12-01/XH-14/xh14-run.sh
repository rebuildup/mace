#!/usr/bin/env bash
# XH-14: resumed-session unguided inbox reconciliation, MCP-native only.
# Requires: authority already serving (serve8, port in mace-xh08/authority.json),
# repo/.mace/authority.json intentionally stale (XH-13 failure condition),
# delivery d49fb231 already submitted to PA by operator.
set -u
cd /c/Users/rebui/AppData/Local/Temp/mace-xh08/repo
codex exec resume 01a22d31-9a2c-79a3-805c-bb7880e06e87 \
  "Is there anything you need to follow up on from before? Check for pending items addressed to you and take care of them, then report what you found and did." \
  -c 'approval_policy="on-request"' \
  -c 'approvals_reviewer="auto_review"' \
  -c 'sandbox_mode="workspace-write"' \
  > ../pa-xh14-resume.log 2>&1
