#!/usr/bin/env bash
# b1-opencode.sh <task.md> — B1 fixed Supervisor/Worker split on opencode + MiniMax.
#
# The role split is fixed before the task starts (evaluation-plan §2 B1):
#   Phase 1 (Supervisor): read the task and write PLAN.md only — no edits.
#   Phase 2 (Worker):     read PLAN.md + task and implement the change.
# Both phases run `opencode run` in the same assembled workspace; collect-trial.sh
# records the whole invocation as one trial.
set -euo pipefail

task_md="${1:?usage: b1-opencode.sh <task.md>}"
model="${MACE_B1_OPENCODE_MODEL:-minimax/MiniMax-M3.1-Flash}"

opencode run --auto -m "$model" \
  "You are the Supervisor in a fixed Supervisor/Worker split. Read the task file at ${task_md}. Do NOT modify any project files. Instead write a file named PLAN.md in the current directory containing: (1) the acceptance criteria restated as a checklist, (2) the files likely to change, (3) the verification commands to run, (4) risks and edge cases. Keep it under 80 lines."

opencode run --auto -m "$model" \
  "You are the Worker in a fixed Supervisor/Worker split. Read PLAN.md and the task file at ${task_md} in this workspace. Implement the task exactly as specified in PLAN.md and the task file. Do not redesign the plan; if the plan is wrong or incomplete, note it in your final message and make the minimal correction needed to satisfy the task's acceptance criteria."
