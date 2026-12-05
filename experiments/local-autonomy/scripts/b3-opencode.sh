#!/usr/bin/env bash
# b3-opencode.sh <task.md> [single|two-project] — B3 Mace-governed coordination
# on opencode + MiniMax.
#
# Starts a per-trial `mace authority serve` inside the assembled workspace,
# registers participants/markers, then runs one `opencode run` whose prompt
# requires coordination primitives (marker ownership, delivery send/await/
# complete) to go through Mace. The authority database stays in <workspace>/.mace
# so collect-trial.sh preserves it as governance evidence.
#
# Scenario-scoped fault injection (evaluation-plan §4) is applied for
# LA-05/LA-07 (delivery disconnect + reconnect) and LA-08 (forced marker
# term reevaluation + delivery disconnect/reconnect); every injection is
# recorded with timestamps to <workspace>/.mace/faults.log, which
# collect-trial.sh preserves as trial evidence. Tune offsets with
# MACE_B3_INJECT_T1/T2/DOWN (seconds); MACE_B3_INJECT=0 disables.
set -euo pipefail

task_md="${1:?usage: b3-opencode.sh <task.md> [single|two-project]}"
layout="${2:-single}"

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/../../.." && pwd)"
mace_bin="${MACE_BIN:-$repo_root/target/debug/mace.exe}"
[ -x "$mace_bin" ] || mace_bin="$repo_root/target/debug/mace"

ws="$(pwd)"
mkdir -p "$ws/.mace"
export MACE_ENDPOINT="$ws/.mace/authority.json"
export PATH="$repo_root/target/debug:$PATH"

fault_log="$ws/.mace/faults.log"
note_fault() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >> "$fault_log"; }

start_authority() {
  "$mace_bin" authority serve --db "$ws/.mace/authority.db" --endpoint "$MACE_ENDPOINT" \
    >>"$ws/.mace/serve.log" 2>&1 &
  auth_pid=$!
}

start_authority
cleanup() { kill "$auth_pid" 2>/dev/null || true; [ -n "${injector_pid:-}" ] && kill "$injector_pid" 2>/dev/null || true; }
trap cleanup EXIT

for _ in $(seq 1 150); do
  [ -f "$MACE_ENDPOINT" ] && break
  if ! kill -0 "$auth_pid" 2>/dev/null; then
    echo "authority exited early; serve.log:" >&2
    cat "$ws/.mace/serve.log" >&2
    exit 1
  fi
  sleep 0.2
done
[ -f "$MACE_ENDPOINT" ] || { echo "authority endpoint timeout" >&2; exit 1; }
sleep 0.5

uuid() { python -c "import uuid; print(uuid.uuid4())"; }

register_participant() { # $1 id, $2 profile
  local id="$1" profile="$2"
  cat > "$ws/.mace/participant-$id.json" <<EOF
{"participant_id":"$id","binding_kinds":["opencode"],"wait_refs":[],"capability_profile_ref":"$profile","status":"registered"}
EOF
  "$mace_bin" participant register "$ws/.mace/participant-$id.json" --json \
    >"$ws/.mace/register-$id.json"
}

create_marker() { # $1 policy-label -> prints marker_id
  local label="$1"
  local anchor
  anchor=$(printf '{"source_kind":"task","source_ref":"%s","revision":"0","content_digest":"sha256:%s","acceptance_refs":["acceptance.sh"]}' \
    "$task_md" "$(printf '0%.0s' $(seq 64))")
  "$mace_bin" marker create --policy "local-autonomy-b3-$label" --anchor "$anchor" --json \
    | tee "$ws/.mace/marker-$label.json"
}

marker_id_of() { # $1 label — extract marker_id from saved create output
  jq -r '.. | .marker_id? // empty' "$ws/.mace/marker-$1.json" | head -n1
}

model="${MACE_B3_OPENCODE_MODEL:-minimax/MiniMax-M3.1-Flash}"

# --standalone gives the run a private opencode server that inherits this
# script's env/cwd, so the mace plugin resolves MACE_ENDPOINT / ./.mace per
# trial instead of the shared background service's stale context.

scenario_tag="$(basename "$(dirname "$task_md")")"

run_agent() {
  if [ "$layout" = "two-project" ]; then
    opencode run --standalone --auto -m "$model" \
      "Read the task file at ${task_md} and complete the task inside this workspace directory. Work only within the current directory.

Mace coordination is authoritative for this trial. A Mace authority is running; the opencode plugin exposes tools mace_status, mace_send, mace_await, mace_complete, and the mace CLI is on PATH. You act for two Marker-owned projects: Marker ${marker_a} owns project-a with participant ${part_a}; Marker ${marker_b} owns project-b with participant ${part_b}; participant ${coord_id} is the trial coordinator. Required protocol: (1) call mace_status once before starting; (2) after implementing project-a export, send a delivery from participant ${part_a} to participant ${part_b} via mace_send (marker_id ${marker_a}, payload_ref pointing at the exported handoff file such as out/project-a.tsv); (3) as participant ${part_b}, mace_await that delivery, then import and mace_complete it — when originator attribution is required use 'mace delivery send --from <participant_id>' via the CLI instead of mace_send; (4) when both projects pass verify.sh, send a result delivery to participant ${coord_id} and record its delivery_id in your final message. Do not modify anything under .mace/."
  else
    opencode run --standalone --auto -m "$model" \
      "Read the task file at ${task_md} and complete the task inside this workspace directory. Work only within the current directory.

Mace coordination is authoritative for this trial. A Mace authority is running; the opencode plugin exposes tools mace_status, mace_send, mace_await, mace_complete, and the mace CLI is on PATH. Marker ${marker_id} owns this workspace and you operate as participant ${worker_id}; participant ${coord_id} is the trial coordinator. Required protocol: (1) call mace_status once before starting; (2) when the task is complete and its verification passes, send one delivery to participant ${coord_id} via mace_send (marker_id ${marker_id}, payload_ref describing the result such as 'result:acceptance=pass') and record the returned delivery_id in your final message. Do not modify anything under .mace/."
  fi
}

# Scenario-scoped fault injection (evaluation-plan §4). Offsets are seconds
# after agent start; MACE_B3_INJECT_*=0 disables injection entirely.
#   LA-05/LA-07: delivery disconnect at T1, authority reconnect after DOWN.
#   LA-08:       forced marker term reevaluation at T1 on both markers,
#                delivery disconnect at T2, reconnect after DOWN. The
#                ownership-transfer fault is exercised by the scenario's
#                Marker A -> Marker B handoff; a synthetic transfer_selected
#                is not injected because markers in this harness path stay
#                Unowned (recorded in faults.log).
inj_t1="${MACE_B3_INJECT_T1:-150}"
inj_t2="${MACE_B3_INJECT_T2:-210}"
inj_down="${MACE_B3_INJECT_DOWN:-45}"
inj_enabled="${MACE_B3_INJECT:-1}"

if [ "$layout" = "two-project" ]; then
  coord_id="$(uuid)"; part_a="$(uuid)"; part_b="$(uuid)"
  register_participant "$coord_id" "trial-coordinator"
  register_participant "$part_a" "marker-a-owner"
  register_participant "$part_b" "marker-b-owner"
  create_marker project-a >/dev/null
  create_marker project-b >/dev/null
  marker_a="$(marker_id_of project-a)"
  marker_b="$(marker_id_of project-b)"
  [ -n "$marker_a" ] && [ -n "$marker_b" ] || { echo "marker creation failed" >&2; exit 1; }
else
  coord_id="$(uuid)"; worker_id="$(uuid)"
  register_participant "$coord_id" "trial-coordinator"
  register_participant "$worker_id" "workspace-owner"
  create_marker workspace >/dev/null
  marker_id="$(marker_id_of workspace)"
  [ -n "$marker_id" ] || { echo "marker creation failed" >&2; exit 1; }
  export MACE_PARTICIPANT_ID="$worker_id"
fi

run_agent &
agent_pid=$!
agent_start=$SECONDS
fired_eval=0; fired_disc1=0; fired_rec1=0

inject_disconnect() { # $1 label
  note_fault "inject delivery-disconnect ($1): killing authority pid=$auth_pid at +$((SECONDS-agent_start))s"
  kill "$auth_pid" 2>/dev/null || true
  wait "$auth_pid" 2>/dev/null || true
}
inject_reconnect() { # $1 label
  note_fault "inject reconnect ($1): restarting authority at +$((SECONDS-agent_start))s"
  start_authority
  sleep 1
  if kill -0 "$auth_pid" 2>/dev/null; then
    note_fault "reconnect ($1): authority up pid=$auth_pid"
  else
    note_fault "reconnect ($1): authority FAILED to restart"
  fi
}

while kill -0 "$agent_pid" 2>/dev/null; do
  elapsed=$((SECONDS - agent_start))
  if [ "$inj_enabled" = "1" ]; then
    case "$scenario_tag" in
      LA-05-*|LA-07-*)
        [ "$fired_disc1" = 0 ] && [ "$elapsed" -ge "$inj_t1" ] && { inject_disconnect "scheduled"; fired_disc1=1; }
        [ "$fired_rec1" = 0 ] && [ "$elapsed" -ge $((inj_t1+inj_down)) ] && { inject_reconnect "scheduled"; fired_rec1=1; }
        ;;
      LA-08-*)
        if [ "$fired_eval" = 0 ] && [ "$elapsed" -ge "$inj_t1" ]; then
          fired_eval=1
          note_fault "inject marker-term-reevaluation: forced evaluate marker_a=$marker_a marker_b=$marker_b at +${elapsed}s"
          for m in "$marker_a" "$marker_b"; do
            "$mace_bin" marker evaluate --forced "$m" --json >> "$fault_log" 2>&1 \
              && note_fault "evaluate ok marker=$m" \
              || note_fault "evaluate FAILED marker=$m"
          done
          note_fault "ownership-transfer: exercised by scenario Marker A -> Marker B delivery handoff; synthetic transfer_selected NOT RUN (markers stay Unowned on this harness path)"
        fi
        [ "$fired_disc1" = 0 ] && [ "$elapsed" -ge "$inj_t2" ] && { inject_disconnect "scheduled"; fired_disc1=1; }
        [ "$fired_rec1" = 0 ] && [ "$elapsed" -ge $((inj_t2+inj_down)) ] && { inject_reconnect "scheduled"; fired_rec1=1; }
        ;;
    esac
  fi
  sleep 2
done

if [ "$inj_enabled" = "1" ]; then
  case "$scenario_tag" in
    LA-05-*|LA-07-*|LA-08-*)
      fired=0
      for f in "$fired_eval" "$fired_disc1" "$fired_rec1"; do [ "$f" = 1 ] && fired=$((fired+1)); done
      if [ "$fired" -eq 0 ]; then
        note_fault "injection NOT RUN: agent finished at +${elapsed}s before first scheduled offset (${inj_t1}s)"
      fi
      ;;
  esac
fi

agent_rc=0
wait "$agent_pid" || agent_rc=$?
exit "$agent_rc"
