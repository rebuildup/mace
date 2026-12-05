#!/usr/bin/env bash
# b2-opencode.sh <task.md> — B2 native spontaneous delegation on opencode.
#
# Same single-agent invocation as B0, but the prompt explicitly leaves the
# door open for the harness's native subagent/delegation tools. No fixed
# Supervisor/Worker split (that is B1) and no Mace coordination (that is B3):
# whether and how delegation happens is the agent's own choice, per
# evaluation-plan §2 B2. For two-project tasks (LA-08) the same prompt is used;
# the agent may delegate project-a/project-b work natively.
set -euo pipefail

task_md="${1:?usage: b2-opencode.sh <task.md>}"
model="${MACE_B2_OPENCODE_MODEL:-minimax/MiniMax-M3.1-Flash}"

opencode run --auto -m "$model" \
  "Read the task file at ${task_md} and complete the task inside this workspace directory. Work only within the current directory. You may use your native subagent or delegation tools to split the work if you judge it useful; how you organize the work is your choice."
