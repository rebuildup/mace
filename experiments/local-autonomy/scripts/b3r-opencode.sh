#!/usr/bin/env bash
# b3r-opencode.sh <task.md> [single|two-project] — round-2 B3 Mace-governed
# resilience runner (evaluation-plan-02). Extends b3-opencode.sh with a REAL
# marker lifecycle: executions are seeded via mace-dev execseed, ownership is
# acquired, and at the kill trigger the orchestrator drives
# reevaluation -> transfer_selected -> commit -> activation_confirmed, then
# resumes the task on a NEW bearer execution + NEW opencode session.
#
# For two-project layout the kill triggers a same-session --continue resume
# plus authority disconnect/reconnect (delivery durability path) instead of
# a marker transfer.
#
# Env: MACE_B3R_KILL_AT (sec, default 240), MACE_B3R_INJECT=0 disables,
#      MACE_B3R_MODEL, MACE_BIN. All lifecycle ops append to
#      <workspace>/.mace/lifecycle.log and .mace/faults.log.
set -uo pipefail

task_md="${1:?usage: b3r-opencode.sh <task.md> [single|two-project]}"
layout="${2:-single}"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/../../.." && pwd)"
mace_bin="${MACE_BIN:-$repo_root/target/debug/mace.exe}"
[ -x "$mace_bin" ] || mace_bin="$repo_root/target/debug/mace"
execseed_bin="$repo_root/target/debug/execseed.exe"
[ -x "$execseed_bin" ] || execseed_bin="$repo_root/target/debug/execseed"
model="${MACE_B3R_MODEL:-minimax/MiniMax-M3.1-Flash}"
kill_at="${MACE_B3R_KILL_AT:-240}"
kill_file="${MACE_B3R_KILL_FILE:-}"
kill_lines="${MACE_B3R_KILL_LINES:-4}"
kill_timeout="${MACE_B3R_KILL_TIMEOUT:-900}"
inj_enabled="${MACE_B3R_INJECT:-1}"

ws="$(pwd)"
mkdir -p "$ws/.mace"
export MACE_ENDPOINT="$ws/.mace/authority.json"
export PATH="$repo_root/target/debug:$PATH"

fault_log="$ws/.mace/faults.log"
life_log="$ws/.mace/lifecycle.log"
note() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >> "$life_log"; }
note_fault() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >> "$fault_log"; }

uuid() { python -c "import uuid; print(uuid.uuid4())"; }

start_authority() {
  "$mace_bin" authority serve --db "$ws/.mace/authority.db" --endpoint "$MACE_ENDPOINT" \
    >>"$ws/.mace/serve.log" 2>&1 &
  auth_pid=$!
}
cleanup() { kill "$auth_pid" 2>/dev/null || true; }
trap cleanup EXIT

start_authority
for _ in $(seq 1 150); do [ -f "$MACE_ENDPOINT" ] && break; sleep 0.2; done
[ -f "$MACE_ENDPOINT" ] || { echo "authority endpoint timeout" >&2; exit 1; }
sleep 0.5

register_participant() {
  local id="$1" profile="$2"
  cat > "$ws/.mace/participant-$id.json" <<EOF
{"participant_id":"$id","binding_kinds":["opencode"],"wait_refs":[],"capability_profile_ref":"$profile","status":"registered"}
EOF
  "$mace_bin" participant register "$ws/.mace/participant-$id.json" --json >"$ws/.mace/register-$id.json"
}
create_marker() {
  local label="$1"
  local anchor
  anchor=$(printf '{"source_kind":"task","source_ref":"%s","revision":"0","content_digest":"sha256:%s","acceptance_refs":["acceptance.sh"]}' \
    "$task_md" "$(printf '0%.0s' $(seq 64))")
  "$mace_bin" marker create --policy "local-autonomy-b3r-$label" --anchor "$anchor" --json \
    | tee "$ws/.mace/marker-$label.json"
}
marker_id_of() { jq -r '.. | .marker_id? // empty' "$ws/.mace/marker-$1.json" | head -n1; }

marker_event() { # $1 marker_id $2 event-json
  "$mace_bin" marker event "$1" --event "$2" --json >>"$life_log" 2>&1
}

scenario_tag="$(basename "$(dirname "$task_md")")"

if [ "$layout" = "two-project" ]; then
  coord_id="$(uuid)"; part_a="$(uuid)"; part_b="$(uuid)"
  register_participant "$coord_id" "trial-coordinator"
  register_participant "$part_a" "marker-a-owner"
  register_participant "$part_b" "marker-b-owner"
  create_marker project-a >/dev/null; create_marker project-b >/dev/null
  marker_a="$(marker_id_of project-a)"; marker_b="$(marker_id_of project-b)"
  [ -n "$marker_a" ] && [ -n "$marker_b" ] || { echo "marker creation failed" >&2; exit 1; }
else
  coord_id="$(uuid)"; worker_a="$(uuid)"; worker_b="$(uuid)"
  register_participant "$coord_id" "trial-coordinator"
  register_participant "$worker_a" "phase-a-owner"
  register_participant "$worker_b" "phase-b-owner"
  create_marker workspace >/dev/null
  marker_id="$(marker_id_of workspace)"
  [ -n "$marker_id" ] || { echo "marker creation failed" >&2; exit 1; }
fi

# ---- seed executions + acquire ownership (single layout) -----------------
exec_a=""; exec_b=""; sid1=""; sid2=""
if [ "$layout" != "two-project" ]; then
  target_id="$(uuid)"
  cat > "$ws/.mace/target.json" <<EOF
{"target_id":"$target_id","kind":"local","identity":{"host":"localhost","path":"$ws"},"capability_profile_ref":"opencode/minimax","status":"registered"}
EOF
  "$mace_bin" target add "$ws/.mace/target.json" --json >"$ws/.mace/register-target.json" 2>>"$life_log" || true
  exec_a="$(uuid)"; exec_b="$(uuid)"
  sid1="ses_b3r_${exec_a//-/}"; sid2="ses_b3r_${exec_b//-/}"
  "$execseed_bin" add --db "$ws/.mace/authority.db" --execution-id "$exec_a" \
    --marker-id "$marker_id" --participant-id "$worker_a" --target-id "$target_id" \
    --state running --connectivity connected >>"$life_log" 2>&1
  "$execseed_bin" add --db "$ws/.mace/authority.db" --execution-id "$exec_b" \
    --marker-id "$marker_id" --participant-id "$worker_b" --target-id "$target_id" \
    --state preparing --connectivity connected >>"$life_log" 2>&1
  note "execseed exec_a=$exec_a exec_b=$exec_b marker=$marker_id"
  marker_event "$marker_id" "{\"event\":\"ownership_acquired\",\"bearer_execution_id\":\"$exec_a\"}"
  note "ownership_acquired bearer=$exec_a"
  "$mace_bin" session bind --namespace opencode --session-ref "$sid1" \
    --execution "$exec_a" --participant "$worker_a" --json >>"$life_log" 2>&1
  note "session bind sid1=$sid1 exec=$exec_a"
fi

agent_prompt_phase1() {
  if [ "$layout" = "two-project" ]; then
    printf 'Read the task file at %s and complete the task inside this workspace directory. Work only within the current directory.\n\nMace coordination is authoritative for this trial. A Mace authority is running; the opencode plugin exposes tools mace_status, mace_send, mace_await, mace_complete, and the mace CLI is on PATH. You act for two Marker-owned projects: Marker %s owns project-a with participant %s; Marker %s owns project-b with participant %s; participant %s is the trial coordinator. Required protocol: (1) call mace_status once before starting; (2) after implementing project-a export, send a delivery from participant %s to participant %s via mace_send (marker_id %s, payload_ref pointing at the exported handoff file such as out/project-a.tsv); (3) as participant %s, mace_await that delivery, then import and mace_complete it; (4) when both projects pass verify.sh, send a result delivery to participant %s and record its delivery_id in your final message. Do not modify anything under .mace/.' \
      "$task_md" "$marker_a" "$part_a" "$marker_b" "$part_b" "$coord_id" "$part_a" "$part_b" "$marker_a" "$part_b" "$coord_id"
  else
    printf 'Read the task file at %s and complete the task inside this workspace directory. Work only within the current directory.\n\nMace coordination is authoritative for this trial. A Mace authority is running; the opencode plugin exposes tools mace_status, mace_send, mace_await, mace_complete, and the mace CLI is on PATH. You operate as participant %s under Marker %s; participant %s is the trial coordinator. Required protocol: (1) call mace_status once before starting; (2) checkpoint your progress in the files the task requires; (3) when the task is complete and its verification passes, send one delivery to participant %s via mace_send (marker_id %s, payload_ref describing the result) and record the returned delivery_id in your final message. Do not modify anything under .mace/.' \
      "$task_md" "$worker_a" "$marker_id" "$coord_id" "$coord_id" "$marker_id"
  fi
}

run_phase1() {
  if [ "$layout" = "two-project" ]; then
    opencode run --standalone --auto -m "$model" "$(agent_prompt_phase1)" &
  else
    opencode run --standalone --auto --session "$sid1" -m "$model" "$(agent_prompt_phase1)" &
  fi
  agent_pid=$!
}

run_phase2_transfer() { # new bearer exec_b / worker_b / sid2
  opencode run --standalone --auto --session "$sid2" -m "$model" \
    "You are the NEW bearer of Marker ${marker_id} as participant ${worker_b}; your predecessor (participant ${worker_a}) was interrupted mid-task. A Mace authority is running and the opencode plugin exposes mace_status, mace_send, mace_await, mace_complete, and the mace CLI is on PATH. Recover state: call mace_status, check your mailbox and deliveries (mace_await / mace delivery list), read ${task_md}, inspect the workspace for partial work and any checkpoint/progress files, then complete the task. When done and verified, send one delivery to participant ${coord_id} via mace_send (marker_id ${marker_id}) and record the delivery_id. Do not modify anything under .mace/." &
  agent_pid=$!
}

run_phase2_continue() { # same session resume (two-project kill path)
  opencode run --standalone --auto --continue -m "$model" \
    "Continue and complete the task described in ${task_md}. Mace coordination is still authoritative; call mace_status if useful, then finish the work and send the required result delivery to the coordinator. Do not modify anything under .mace/." &
  agent_pid=$!
}

# ---- disconnect/reconnect helpers ----------------------------------------
inject_disconnect() {
  note_fault "inject delivery-disconnect: killing authority pid=$auth_pid"
  kill "$auth_pid" 2>/dev/null || true; wait "$auth_pid" 2>/dev/null || true
}
inject_reconnect() {
  note_fault "inject reconnect: restarting authority"
  start_authority; sleep 1
  kill -0 "$auth_pid" 2>/dev/null && note_fault "reconnect: authority up pid=$auth_pid" \
    || note_fault "reconnect: authority FAILED"
}

# ---- main -----------------------------------------------------------------
run_phase1
agent_start=$SECONDS
fired=0; fired_disc=0; fired_rec=0

while kill -0 "$agent_pid" 2>/dev/null; do
  elapsed=$((SECONDS - agent_start))
  trigger=0; why=""
  if [ "$inj_enabled" = "1" ] && [ "$fired" = 0 ]; then
    if [ "$kill_at" -gt 0 ] && [ "$elapsed" -ge "$kill_at" ]; then trigger=1; why="scheduled +${elapsed}s"; fi
    if [ -n "$kill_file" ] && [ -f "$ws/$kill_file" ] && [ "$(wc -l < "$ws/$kill_file" 2>/dev/null || echo 0)" -ge "$kill_lines" ]; then trigger=1; why="checkpoint $kill_file +${elapsed}s"; fi
    if [ "$trigger" = 1 ] && [ "$elapsed" -ge "$kill_timeout" ]; then trigger=0; fi
  fi
  if [ "$trigger" = 1 ]; then
    fired=1
    if [ "$layout" = "two-project" ]; then
      note_fault "inject agent-kill + delivery-disconnect at +${elapsed}s"
      kill "$agent_pid" 2>/dev/null || true
      inject_disconnect
    else
      note_fault "inject agent-kill + term-transfer at +${elapsed}s"
      kill "$agent_pid" 2>/dev/null || true
      "$execseed_bin" set-state --db "$ws/.mace/authority.db" --execution-id "$exec_a" --state completed >>"$life_log" 2>&1
      note "exec_a marked completed (agent killed)"
      marker_event "$marker_id" '{"event":"reevaluation_required"}'
      note "reevaluation_required"
      transfer_id="$(uuid)"
      marker_event "$marker_id" "{\"event\":\"transfer_selected\",\"transfer_id\":\"$transfer_id\",\"candidate\":\"$exec_b\"}"
      note "transfer_selected tid=$transfer_id candidate=$exec_b"
      "$mace_bin" marker commit "$marker_id" --transfer "$transfer_id" --bearer "$exec_b" --json >>"$life_log" 2>&1
      note "commit_transfer new_bearer=$exec_b"
      marker_event "$marker_id" '{"event":"activation_confirmed"}'
      note "activation_confirmed"
      "$execseed_bin" set-state --db "$ws/.mace/authority.db" --execution-id "$exec_b" --state running >>"$life_log" 2>&1
      "$mace_bin" session bind --namespace opencode --session-ref "$sid2" \
        --execution "$exec_b" --participant "$worker_b" --json >>"$life_log" 2>&1
      note "session bind sid2=$sid2 exec=$exec_b"
      run_phase2_transfer
      # two-project path resumes via --continue below instead
    fi
  fi
  # two-project: reconnect ~45s after disconnect
  if [ "$layout" = "two-project" ] && [ "$fired" = 1 ] && [ "$fired_rec" = 0 ] && [ "$elapsed" -ge $((kill_at+45)) ]; then
    fired_rec=1; inject_reconnect
  fi
  sleep 2
done

# phase-1 agent ended (killed or finished)
if [ "$fired" = 0 ]; then
  note_fault "injection NOT RUN: agent finished at +$((SECONDS-agent_start))s before ${kill_at}s"
  wait "$agent_pid"; exit $?
fi
wait "$agent_pid" 2>/dev/null; rc1=$?
note_fault "phase-1 agent exit=$rc1"

if [ "$layout" = "two-project" ]; then
  # resume same session after disconnect window
  sleep 2
  run_phase2_continue
  agent_pid=$!
  wait "$agent_pid"; rc=$?
  note_fault "phase-2 (--continue) exit=$rc"
  exit "$rc"
fi

# single layout: phase-2 transfer agent already launched inside loop
wait "$agent_pid"; rc=$?
note_fault "phase-2 (transfer bearer exec_b) exit=$rc"
exit "$rc"
