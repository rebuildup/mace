#!/usr/bin/env bash
# collect-probe.sh — run a native-binding probe command and capture evidence
# in the standard layout:
#   results/<UTC-date>/<probe_id>/<harness>/run-<n>/{stdout.log,stderr.log,command.txt,result.json}
#
# Usage:
#   collect-probe.sh --probe A-01 --harness claude-code [--run N] [--note TEXT] -- <command...>
#
# The script never invents results: result.json is emitted with
# "result": "unverified" and must be edited by the operator after reviewing
# the captured logs. Secrets are masked via redact-file.sh, but manual review
# is still required before committing evidence.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
RESULTS="${ROOT}/results"

probe_id=""
harness=""
run_no=""
note=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --probe)   probe_id="$2"; shift 2 ;;
    --harness) harness="$2"; shift 2 ;;
    --run)     run_no="$2"; shift 2 ;;
    --note)    note="$2"; shift 2 ;;
    --)        shift; break ;;
    *)         echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ -z "$probe_id" ] || [ -z "$harness" ] || [ "$#" -eq 0 ]; then
  echo "usage: $0 --probe A-01 --harness <name> [--run N] [--note TEXT] -- <command...>" >&2
  exit 2
fi

if ! [[ "$probe_id" =~ ^A-(0[1-9]|1[0-4])$ ]]; then
  echo "invalid probe id: $probe_id (expected A-01..A-14)" >&2
  exit 2
fi

# Default run number: next unused run-N under today's directory.
date_utc="$(date -u +%Y-%m-%d)"
base="${RESULTS}/${date_utc}/${probe_id}/${harness}"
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

# Record the exact reproduction command before execution.
printf '%s\n' "$*" > "${outdir}/command.txt"
[ -n "$note" ] && printf '%s\n' "$note" > "${outdir}/note.txt"

set +e
"$@" > "${outdir}/stdout.log" 2> "${outdir}/stderr.log"
status=$?
set -e
printf '%s\n' "$status" > "${outdir}/exit-code.txt"

"${SCRIPT_DIR}/redact-file.sh" "${outdir}/stdout.log" "${outdir}/stderr.log" "${outdir}/command.txt" 2>/dev/null || true

# Emit a ProbeResult skeleton. environment_ref must be filled by the operator
# (path to the environment record used for this run).
fixture_sha="$(git -C "${ROOT}/../.." rev-parse HEAD 2>/dev/null || echo unknown)"
cat > "${outdir}/result.json" <<EOF
{
  "probe_id": "${probe_id}",
  "harness": "${harness}",
  "harness_version": "TODO",
  "environment_ref": "TODO:path/to/environment-record.json",
  "capability": "TODO:see probe-catalog.json",
  "result": "unverified",
  "observations": ["TODO:record what was actually observed"],
  "evidence_refs": ["run-${run_no}/stdout.log", "run-${run_no}/stderr.log", "run-${run_no}/command.txt", "run-${run_no}/exit-code.txt"],
  "reproduction": [
    "fixture: experiments/native-binding/fixture @ ${fixture_sha}",
    "command: $(printf '%s' "$*" | sed 's/"/\\"/g')"
  ],
  "limitations": []
}
EOF

echo "captured run ${run_no} -> ${outdir} (exit ${status})"
echo "next: fill result.json fields, then validate with: cargo run -p mace-dev --bin probecheck -- ${outdir}/result.json"
exit 0
