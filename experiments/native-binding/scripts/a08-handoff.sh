#!/usr/bin/env bash
# a08-handoff.sh — A-08 probe helper: interrupt a running session via the
# server API (safe stop boundary), then continue the SAME session with a
# follow-up prompt to prove the stop leaves a clean, resumable boundary.
#
# Requires OPENCODE_PASSWORD and OPENCODE_SERVER_URL. Usage:
#   a08-handoff.sh <label> <outdir>
set -euo pipefail

label="${1:?usage: a08-handoff.sh <label> <outdir>}"
outdir="${2:?outdir required}"
mkdir -p "$outdir"
server="${OPENCODE_SERVER_URL:-http://127.0.0.1:49152}"
: "${OPENCODE_PASSWORD:?OPENCODE_PASSWORD required}"

phase1="$outdir/phase1-events.jsonl"
phase2="$outdir/phase2-events.jsonl"
errlog="$outdir/client.stderr.log"
: >"$phase1"; : >"$phase2"; : >"$errlog"

title="mace-a08h-$label-$(date +%s)"
# Phase 1: long turn, interrupted mid-flight.
bun 'C:\Users\rebui\.dotfiles\script\agent.ts' opencode openrouter-free -- \
  --server "$server" run --format json --archived \
  --title "$title" \
  "Write a very detailed 1500-word essay about the history of computing, then stop." \
  >"$phase1" 2>>"$errlog" &
pid=$!

sid=""
for _ in $(seq 1 30); do
  sleep 2
  snap="$(MSYS_NO_PATHCONV=1 opencode --server "$server" api get /api/session 2>/dev/null || true)"
  sid="$(printf '%s' "$snap" | python -c '
import sys, json
try:
    d = json.load(sys.stdin)
except Exception:
    sys.exit(0)
for s in d.get("data", []):
    if str(s.get("title","")).startswith(sys.argv[1]):
        print(s.get("id")); break
' "$title" 2>/dev/null || true)"
  [ -n "$sid" ] && break
done
echo "session=$sid"
sleep 5
if [ -n "$sid" ]; then
  echo "interrupt response: $(MSYS_NO_PATHCONV=1 opencode --server "$server" api post "/api/session/$sid/interrupt" 2>&1 | head -1)"
fi
set +e
wait "$pid"; rc1=$?
set -e
echo "phase1 client exit=$rc1"

# Phase 2: continue the same session — proves the interrupt left a resumable boundary.
if [ -n "$sid" ]; then
  bun 'C:\Users\rebui\.dotfiles\script\agent.ts' opencode openrouter-free -- \
    --server "$server" run --format json --archived \
    --session "$sid" \
    "Reply with exactly: RESUMED" \
    >"$phase2" 2>>"$errlog"
  rc2=$?
  echo "phase2 client exit=$rc2"
  MSYS_NO_PATHCONV=1 opencode --server "$server" api get "/api/session/$sid" >"$outdir/server-session.json" 2>/dev/null || true
fi
echo "events=$phase1,$phase2 stderr=$errlog"
exit 0
