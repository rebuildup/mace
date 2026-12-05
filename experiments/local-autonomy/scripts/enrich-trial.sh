#!/usr/bin/env bash
# enrich-trial.sh [run-dir ...] — fill measurable trial.json fields from
# evidence already captured in the run directory:
#
#   inference_usage        "tokens used" totals parsed from stderr.log
#                          (only when the field is still a placeholder)
#   communication_integrity / transfer / recovery / operational_footprint
#                          extracted from <run>/workspace/.mace/authority.db
#                          and .mace/faults.log for B3 trials
#
# With no arguments, processes every run dir containing trial.json under
# experiments/local-autonomy/results/. Writes <run>/governance.json for
# runs that have a Mace authority database. Never changes completion.result.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RESULTS="$ROOT/results"

if [ "$#" -gt 0 ]; then
  run_dirs=("$@")
else
  run_dirs=()
  while IFS= read -r d; do run_dirs+=("$d"); done \
    < <(find "$RESULTS" -name trial.json -type f -exec dirname {} \; | sort)
fi

for run_dir in "${run_dirs[@]}"; do
  tj="$run_dir/trial.json"
  [ -f "$tj" ] || { echo "skip $run_dir (no trial.json)"; continue; }

  # --- inference usage from stderr.log "tokens used" blocks -------------
  if [ -f "$run_dir/stderr.log" ]; then
    tokens=$(grep -A1 'tokens used' "$run_dir/stderr.log" \
      | grep -o '[0-9][0-9,]*' | tr -d ',' | awk '{s+=$1} END{print s+0}')
    cur=$(jq -r .inference_usage "$tj")
    case "$cur" in
      "see stderr.log"|"Unknown"|"")
        if [ "$tokens" -gt 0 ] 2>/dev/null; then
          jq --arg v "$tokens tokens (opencode stderr.log)" \
            '.inference_usage = $v' "$tj" > "$tj.tmp" && mv "$tj.tmp" "$tj"
          echo "$run_dir: inference_usage = $tokens tokens"
        fi
        ;;
    esac
  fi

  # --- B3 governance evidence -------------------------------------------
  db="$run_dir/workspace/.mace/authority.db"
  if [ ! -f "$db" ] && [ -f "$run_dir/workspace/faults.log" ]; then
    # br-opencode.sh resilience runs: no authority DB, but faults.log at
    # workspace root records kill/resume events.
    python - "$run_dir" <<'PYEOF'
import json, os, sys
run_dir = sys.argv[1]
ws = os.path.join(run_dir, "workspace")
faults = []
fp = os.path.join(ws, "faults.log")
if os.path.exists(fp):
    with open(fp, encoding="utf-8", errors="replace") as fh:
        faults = [l.rstrip("\n") for l in fh if l.strip()]
tj_path = os.path.join(run_dir, "trial.json")
tj = json.load(open(tj_path, encoding="utf-8"))
kills = [l for l in faults if "agent-kill" in l]
resumes = [l for l in faults if "resume" in l.lower() or "restarting" in l.lower()]
nr = [l for l in faults if "never fired" in l or "no resume" in l.lower()]
parts = []
if kills:
    parts.append(f"agent-kill injected x{len(kills)}")
if resumes:
    parts.append(f"resume attempted x{len(resumes)}")
if nr:
    parts.append("kill trigger did not fire (" + "; ".join(nr) + ")")
tj["recovery"] = "; ".join(parts) if parts else "faults.log present but no recognized events"
tj["operational_footprint"] = "no authority store (baseline condition); CPU/RSS/process telemetry Unknown"
tj["unknowns"] = [u for u in tj.get("unknowns", [])
                  if tj.get(u, "Unknown") in ("Unknown", "TODO", None, "")]
refs = tj.setdefault("evidence_refs", [])
for extra in ("workspace/faults.log",):
    if os.path.exists(os.path.join(run_dir, extra)) and extra not in refs:
        refs.append(extra)
with open(tj_path, "w", encoding="utf-8") as fh:
    json.dump(tj, fh, indent=2)
    fh.write("\n")
print(f"{run_dir}: baseline resilience fields updated")
PYEOF
    continue
  fi
  [ -f "$db" ] || continue

  python - "$run_dir" "$db" <<'PYEOF'
import json, os, sqlite3, sys

run_dir, db_path = sys.argv[1], sys.argv[2]
mace_dir = os.path.join(run_dir, "workspace", ".mace")

def table_rows(conn, table):
    try:
        cols = [d[1] for d in conn.execute(f"pragma table_info({table})")]
        return [dict(zip(cols, r)) for r in conn.execute(f"select * from {table}")]
    except sqlite3.Error:
        return []

conn = sqlite3.connect(db_path)
markers, participants, deliveries = table_rows(conn, "markers"), table_rows(conn, "participants"), table_rows(conn, "deliveries")
receipts = table_rows(conn, "operation_receipts")
transitions = table_rows(conn, "transition_log")

part_ids = set()
for p in participants:
    try:
        rec = json.loads(p.get("record") or p.get("payload") or "{}")
        part_ids.add(rec.get("participant_id") or p.get("participant_id") or "")
    except Exception:
        pass
# participants table stores JSON in one column; fall back to raw scan
if not part_ids:
    for p in participants:
        for v in p.values():
            if isinstance(v, str) and "participant_id" in v:
                try:
                    part_ids.add(json.loads(v).get("participant_id"))
                except Exception:
                    pass

deliveries_out = []
misdelivery = []
dup_ids = set()
seen = set()
for d in deliveries:
    rec = {}
    for v in d.values():
        if isinstance(v, str) and '"delivery_id"' in v:
            try:
                rec = json.loads(v)
                break
            except Exception:
                pass
    did = rec.get("delivery_id") or d.get("delivery_id")
    if did in seen:
        dup_ids.add(did)
    seen.add(did)
    addr = (rec.get("address") or {}).get("participant_id")
    orig = rec.get("originator")
    state = rec.get("state")
    deliveries_out.append({
        "delivery_id": did,
        "marker_id": rec.get("marker_id"),
        "originator": orig,
        "address_participant": addr,
        "state": state,
        "payload_ref": rec.get("payload_ref"),
    })
    if addr and part_ids and addr not in part_ids:
        misdelivery.append(f"{did}: address {addr} not a registered participant")
    if orig and part_ids and orig not in part_ids:
        misdelivery.append(f"{did}: originator {orig} not a registered participant")

marker_states = []
for m in markers:
    rec = {}
    for v in m.values():
        if isinstance(v, str) and '"marker_id"' in v:
            try:
                rec = json.loads(v)
                break
            except Exception:
                pass
    marker_states.append({
        "marker_id": rec.get("marker_id") or m.get("marker_id"),
        "status": rec.get("status") or m.get("status"),
        "current_generation": rec.get("current_generation", m.get("current_generation")),
    })

ops = {}
for r in receipts:
    method = r.get("method") or ""
    ops[method] = ops.get(method, 0) + 1

faults = []
faults_path = os.path.join(mace_dir, "faults.log")
if os.path.exists(faults_path):
    with open(faults_path, encoding="utf-8", errors="replace") as fh:
        faults = [line.rstrip("\n") for line in fh if line.strip()]

db_bytes = os.path.getsize(db_path)
wal = db_path + "-wal"
if os.path.exists(wal):
    db_bytes += os.path.getsize(wal)

gov = {
    "markers": marker_states,
    "participants_registered": len(participants),
    "deliveries": deliveries_out,
    "delivery_duplicate_ids": sorted(dup_ids),
    "misdelivery_flags": misdelivery,
    "operation_counts": ops,
    "transition_count": len(transitions),
    "faults_log": faults,
    "authority_db_bytes": db_bytes,
}
with open(os.path.join(run_dir, "governance.json"), "w", encoding="utf-8") as fh:
    json.dump(gov, fh, indent=2)

# --- update trial.json ---------------------------------------------------
tj_path = os.path.join(run_dir, "trial.json")
with open(tj_path, encoding="utf-8") as fh:
    tj = json.load(fh)

states = sorted({d["state"] for d in deliveries_out if d["state"]})
if deliveries_out:
    ci = (f"{len(deliveries_out)} delivery(ies) observed; states={states}; "
          f"participants_registered={len(participants)}")
    if misdelivery:
        ci += "; MISDELIVERY: " + "; ".join(misdelivery)
    if dup_ids:
        ci += f"; DUPLICATE delivery ids: {sorted(dup_ids)}"
    if not misdelivery and not dup_ids:
        ci += "; no misdelivery or duplicate detected"
else:
    ci = "no deliveries recorded in authority.db"
tj["communication_integrity"] = ci

owned = [m for m in marker_states if m.get("status") not in (None, "unowned", "Unowned")]
if owned:
    tj["transfer"] = "marker ownership states observed: " + ", ".join(
        f"{m['marker_id']}={m['status']}" for m in marker_states)
else:
    tj["transfer"] = ("no ownership transfer exercised; "
                      f"{len(marker_states)} marker(s) remained unowned")

inj_lines = [l for l in faults if l.startswith("20") and ("inject" in l or "NOT RUN" in l)]
if inj_lines:
    disc = any("disconnect" in l for l in inj_lines)
    rec = any("reconnect" in l for l in inj_lines)
    ev = any("reevaluation" in l for l in inj_lines)
    kill = any("agent-kill" in l for l in inj_lines)
    xfer = any("term-transfer" in l for l in inj_lines)
    parts = []
    if kill:
        parts.append("agent-kill injected")
    if xfer:
        parts.append("term transfer lifecycle exercised")
    if disc:
        parts.append("delivery disconnect injected")
    if rec:
        parts.append("authority reconnect observed" if any("authority up" in l for l in faults) else "reconnect attempted")
    if ev:
        parts.append("forced term reevaluation injected")
    if "NOT RUN" in " ".join(inj_lines):
        parts.append("injection window missed (agent finished early)")
    tj["recovery"] = "; ".join(parts) if parts else "faults.log present but no recognized injections"
else:
    tj["recovery"] = "no fault injection applicable to this scenario/condition"

tj["operational_footprint"] = f"authority.db(+wal)={db_bytes} bytes; CPU/RSS/process telemetry Unknown"

# refresh unknowns: drop entries now filled
tj["unknowns"] = [u for u in tj.get("unknowns", [])
                  if tj.get(u, "Unknown") in ("Unknown", "TODO", None, "")]
refs = tj.setdefault("evidence_refs", [])
for extra in ("governance.json", "workspace/.mace/faults.log", "workspace/.mace/lifecycle.log", "workspace/.mace/authority.db"):
    p = os.path.join(run_dir, extra)
    if os.path.exists(p) and extra not in refs:
        refs.append(extra)

with open(tj_path, "w", encoding="utf-8") as fh:
    json.dump(tj, fh, indent=2)
    fh.write("\n")
print(f"{run_dir}: governance fields updated")
PYEOF
  rc=$?
  [ $rc -ne 0 ] && echo "enrich failed for $run_dir (python rc=$rc)"
done
