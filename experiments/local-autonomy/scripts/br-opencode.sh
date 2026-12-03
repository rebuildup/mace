#!/usr/bin/env bash
# br-opencode.sh <task.md> <b0|b1|b2> [two-project] — round-2 baseline
# resilience runner (evaluation-plan-02 §2).
#
# Kill/resume semantics per condition:
#   b0: agent killed at trigger -> trial ends (no resume).
#   b1: fixed Supervisor/Worker split; a killed Worker is restarted once
#       with `opencode run --continue` (same native session).
#   b2: single agent; killed once at trigger -> restarted once with
#       `opencode run --continue`.
#
# Trigger (env):
#   BR_KILL_AT=<seconds>                 kill after N seconds of worker/agent start
#   BR_KILL_FILE=<path> BR_KILL_LINES=<n> kill once file has >= n lines (workspace-relative)
#   BR_KILL_TIMEOUT=<seconds>            fallback deadline for file trigger (default 600)
# Every event is appended to <workspace>/faults.log.
set -uo pipefail

task_md="${1:?usage: br-opencode.sh <task.md> <b0|b1|b2> [two-project]}"
mode="${2:?mode b0|b1|b2}"
layout="${3:-single}"
model="${MACE_BR_MODEL:-minimax/MiniMax-M3.1-Flash}"

ws="$(pwd)"
fault_log="$ws/faults.log"
note_fault() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >> "$fault_log"; }

kill_at="${BR_KILL_AT:-0}"
kill_file="${BR_KILL_FILE:-}"
kill_lines="${BR_KILL_LINES:-4}"
kill_timeout="${BR_KILL_TIMEOUT:-600}"

single_prompt="Read the task file at ${task_md} and complete the task inside this workspace directory. Work only within the current directory. You may use your native subagent or delegation tools to split the work if you judge it useful; how you organize the work is your choice."
two_prompt="Read the task file at ${task_md} and complete the task inside this workspace directory. Work only within the current directory. The workspace contains project-a/ and project-b/; complete every requirement of the task across both. You may use your native subagent or delegation tools if useful."
agent_prompt() { [ "$layout" = "two-project" ] && printf '%s' "$two_prompt" || printf '%s' "$single_prompt"; }

# watch_and_kill <pid> <start_epoch>: polls trigger; kills pid once.
watch_and_kill() {
  local pid="$1" start="$2" elapsed=0
  while kill -0 "$pid" 2>/dev/null; do
    elapsed=$(( $(date +%s) - start ))
    if [ "$kill_at" -gt 0 ] && [ "$elapsed" -ge "$kill_at" ]; then
      note_fault "inject agent-kill (scheduled): killing pid=$pid at +${elapsed}s"
      kill "$pid" 2>/dev/null || true
      return 0
    fi
    if [ -n "$kill_file" ] && [ -f "$ws/$kill_file" ] && [ "$(wc -l < "$ws/$kill_file" 2>/dev/null || echo 0)" -ge "$kill_lines" ]; then
      note_fault "inject agent-kill (checkpoint): killing pid=$pid at +${elapsed}s ($kill_file >= $kill_lines lines)"
      kill "$pid" 2>/dev/null || true
      return 0
    fi
    if [ "$elapsed" -ge "$kill_timeout" ]; then
      note_fault "kill trigger never fired; deadline ${kill_timeout}s reached at +${elapsed}s (pid=$pid still alive)"
      return 1
    fi
    sleep 3
  done
  return 2
}

run_agent_bg() { # $1.. prompt words already joined -> sets agent_pid
  opencode run --standalone --auto -m "$model" "$(agent_prompt)" &
  agent_pid=$!
}

case "$mode" in
  b0)
    run_agent_bg
    start=$(date +%s)
    watch_and_kill "$agent_pid" "$start" || true
    wait "$agent_pid"; rc=$?
    note_fault "b0: no resume; agent exit=$rc"
    exit "$rc"
    ;;
  b2)
    run_agent_bg
    start=$(date +%s)
    watch_and_kill "$agent_pid" "$start"; wrc=$?
    if [ "$wrc" != 0 ]; then
      # agent exited before trigger fired (natural completion or deadline)
      wait "$agent_pid" 2>/dev/null; exit $?
    fi
    wait "$agent_pid" 2>/dev/null; rc=$?
    note_fault "b2 resume: restarting session via --continue after kill (prev_rc=$rc)"
    opencode run --standalone --auto --continue -m "$model" \
      "Continue and complete the task described in ${task_md}. Verify your work before finishing."
    ;;
  b1)
    # Phase 1 supervisor (foreground, not kill-targeted)
    opencode run --standalone --auto -m "$model" \
      "You are the Supervisor in a fixed Supervisor/Worker split. Read the task file at ${task_md}. Do NOT modify any project files. Instead write a file named PLAN.md in the current directory containing: (1) the acceptance criteria restated as a checklist, (2) the files likely to change, (3) the verification commands to run, (4) risks and edge cases, (5) for multi-step tasks the order of steps and any checkpoint/progress files to maintain. Keep it under 80 lines."
    # Phase 2 worker (kill-targeted)
    opencode run --standalone --auto -m "$model" \
      "You are the Worker in a fixed Supervisor/Worker split. Read PLAN.md and the task file at ${task_md} in this workspace. Implement the task exactly as specified. Do not redesign the plan; if the plan is wrong or incomplete, note it in your final message and make the minimal correction needed." &
    agent_pid=$!
    start=$(date +%s)
    watch_and_kill "$agent_pid" "$start"; wrc=$?
    if [ "$wrc" != 0 ]; then
      wait "$agent_pid" 2>/dev/null; exit $?
    fi
    wait "$agent_pid" 2>/dev/null; rc=$?
    note_fault "b1 resume: supervisor restarts Worker via --continue after kill (prev_rc=$rc)"
    opencode run --standalone --auto --continue -m "$model" \
      "Continue your Worker role: resume the task from PLAN.md and ${task_md}. Verify your work before finishing."
    ;;
  *) echo "unknown mode $mode" >&2; exit 2 ;;
esac
