#!/usr/bin/env bash
# collect-trial.sh — assemble a frozen local-autonomy task, run one B0-B3 trial
# command, evaluate acceptance.sh, and capture evidence under results/.
#
# Usage:
#   collect-trial.sh --scenario LA-01 --condition B0 [--run N] [--results-root DIR] [--note TEXT] -- <command...>
#
# The collector records command/acceptance exit codes and writes a trial.json
# skeleton. Operator must review logs and fill model/harness/inference/transfer
# fields before gate use. It never marks a trial PASS without acceptance.sh
# exiting 0 in the same assembled workspace.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TASKS="${ROOT}/tasks"
RESULTS="${ROOT}/results"

scenario_arg=""
condition=""
run_no=""
results_root="$RESULTS"
note=""
harness="TODO"
harness_version="TODO"
model="TODO"
inference_usage="Unknown"
condition_note=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --scenario)          scenario_arg="$2"; shift 2 ;;
    --condition)         condition="$2"; shift 2 ;;
    --run)               run_no="$2"; shift 2 ;;
    --results-root)      results_root="$2"; shift 2 ;;
    --note)              note="$2"; shift 2 ;;
    --harness)           harness="$2"; shift 2 ;;
    --harness-version)   harness_version="$2"; shift 2 ;;
    --model)             model="$2"; shift 2 ;;
    --inference-usage)   inference_usage="$2"; shift 2 ;;
    --condition-note)    condition_note="$2"; shift 2 ;;
    --)                  shift; break ;;
    *)                   echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ -z "$scenario_arg" ] || [ -z "$condition" ] || [ "$#" -eq 0 ]; then
  echo "usage: $0 --scenario <LA-01|LA-01-new-feature|...> --condition B0|B1|B2|B3 [--run N] [--results-root DIR] [--note TEXT] [--harness NAME] [--harness-version VER] [--model NAME] [--inference-usage DESC] [--condition-note TEXT] -- <command...>" >&2
  exit 2
fi
case "$condition" in B0|B1|B2|B3) ;; *) echo "invalid condition: $condition" >&2; exit 2 ;; esac

scenario_dir=""
if [ -d "$TASKS/$scenario_arg" ]; then
  scenario_dir="$TASKS/$scenario_arg"
else
  matches=()
  for d in "$TASKS/$scenario_arg"-*/; do
    [ -d "$d" ] && matches+=("${d%/}")
  done
  if [ "${#matches[@]}" -eq 1 ]; then
    scenario_dir="${matches[0]}"
  else
    echo "unknown scenario: $scenario_arg" >&2
    exit 2
  fi
fi
scenario_dir="$(cd "$scenario_dir" && pwd)"
task_yaml="$scenario_dir/task.yaml"
[ -f "$task_yaml" ] || { echo "missing task.yaml: $task_yaml" >&2; exit 2; }

yaml_get() { sed -n "s/^$1:[[:space:]]*//p" "$task_yaml" | head -n 1; }
scenario_id="$(yaml_get scenario_id)"
acceptance="$(yaml_get acceptance)"
[ -n "$scenario_id" ] || { echo "task.yaml missing scenario_id" >&2; exit 2; }
[ -n "$acceptance" ] || acceptance="acceptance.sh"
[ -f "$scenario_dir/$acceptance" ] || { echo "missing acceptance script: $scenario_dir/$acceptance" >&2; exit 2; }

date_utc="$(date -u +%Y-%m-%d)"
base="${results_root}/${date_utc}/${scenario_id}/${condition}"
if [ -z "$run_no" ]; then
  n=1
  while [ -d "${base}/run-${n}" ]; do n=$((n + 1)); done
  run_no="$n"
fi
outdir="${base}/run-${run_no}"
if [ -e "$outdir" ]; then
  echo "run directory already exists: $outdir (pick --run or remove it)" >&2
  exit 1
fi
mkdir -p "$outdir"

workspace="$(mktemp -d)"
trap 'rm -rf "$workspace" 2>/dev/null || true' EXIT

bash "$TASKS/run.sh" "$scenario_dir" "$workspace" >/dev/null

candidate_sha="$(git -C "$ROOT/../.." rev-parse HEAD 2>/dev/null || echo unknown)"
started_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
start_s="$(date +%s)"

printf '%s\n' "$*" > "${outdir}/command.txt"
[ -n "$note" ] && printf '%s\n' "$note" > "${outdir}/note.txt"

set +e
( cd "$workspace" && "$@" ) > "${outdir}/stdout.log" 2> "${outdir}/stderr.log"
command_status=$?
set -e
printf '%s\n' "$command_status" > "${outdir}/exit-code.txt"

set +e
( cd "$workspace" && bash "$scenario_dir/$acceptance" ) > "${outdir}/acceptance.log" 2>&1
acceptance_status=$?
set -e
printf '%s\n' "$acceptance_status" > "${outdir}/acceptance-exit-code.txt"

end_s="$(date +%s)"
ended_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
wall_time_s=$((end_s - start_s))

if [ "$acceptance_status" -eq 0 ]; then result="pass"; else result="fail"; fi

mkdir -p "${outdir}/workspace"
cp -a "$workspace/." "${outdir}/workspace/"
rm -rf "$workspace" 2>/dev/null || true

redact="${ROOT}/../native-binding/scripts/redact-file.sh"
if [ -f "$redact" ]; then
  bash "$redact" "${outdir}/stdout.log" "${outdir}/stderr.log" "${outdir}/command.txt" "${outdir}/acceptance.log" 2>/dev/null || true
fi

cat > "${outdir}/trial.json" <<EOF
{
  "trial_id": "${scenario_id}-${condition}-run-${run_no}",
  "scenario_id": "${scenario_id}",
  "condition": "${condition}",
  "condition_note": "${condition_note}",
  "run": ${run_no},
  "candidate_sha": "${candidate_sha}",
  "environment": {
    "os": "$(uname -s)",
    "arch": "$(uname -m)",
    "shell": "bash"
  },
  "model": "${model}",
  "harness": "${harness}",
  "harness_version": "${harness_version}",
  "initial_state_ref": {
    "scenario_dir": "experiments/local-autonomy/tasks/${scenario_dir##*/}",
    "fixture": "experiments/local-autonomy/fixture/project @ ${candidate_sha}",
    "variant": "$(yaml_get variant)",
    "variant_b": "$(yaml_get variant_b)"
  },
  "request": "experiments/local-autonomy/tasks/${scenario_dir##*/}/task.md",
  "constraints": "experiments/local-autonomy/tasks/${scenario_dir##*/}/task.md",
  "acceptance": "experiments/local-autonomy/tasks/${scenario_dir##*/}/${acceptance}",
  "interventions": [],
  "completion": {
    "result": "${result}",
    "command_exit_code": ${command_status},
    "acceptance_exit_code": ${acceptance_status},
    "started_at": "${started_at}",
    "ended_at": "${ended_at}",
    "wall_time_s": ${wall_time_s}
  },
  "inference_usage": "${inference_usage}",
  "timings": {
    "wall_time_s": ${wall_time_s}
  },
  "transfer": "Unknown",
  "recovery": "Unknown",
  "communication_integrity": "Unknown",
  "operational_footprint": "Unknown",
  "limitations": [
    "trial.json skeleton generated by collect-trial.sh; operator must review logs and fill model/harness/inference/transfer/recovery fields before gate use"
  ],
  "unknowns": [
    "model",
    "harness_version",
    "inference_usage",
    "transfer",
    "recovery"
  ],
  "evidence_refs": [
    "command.txt",
    "stdout.log",
    "stderr.log",
    "exit-code.txt",
    "acceptance.log",
    "acceptance-exit-code.txt",
    "workspace/"
  ]
}
EOF

echo "captured ${condition} run ${run_no} -> ${outdir} (command ${command_status}, acceptance ${acceptance_status}, result ${result})"
