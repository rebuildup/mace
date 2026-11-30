#!/usr/bin/env bash
# a08-interrupt.sh — A-08/A-09 probe helper: start a session on `opencode
# serve`, send POST /api/session/<id>/interrupt mid-turn, then observe the
# client outcome and final server-side session state.
#
# Requires OPENCODE_PASSWORD and OPENCODE_SERVER_URL. Usage:
#   a08-interrupt.sh <label> <outdir>
# Writes <outdir>/events.jsonl, <outdir>/client.stderr.log,
# <outdir>/server-session.json; poll/interrupt timeline -> stdout.
set -euo pipefail

label="${1:?usage: a08-interrupt.sh <label> <outdir>}"
outdir="${2:?outdir required}"
mkdir -p "$outdir"
server="${OPENCODE_SERVER_URL:-http://127.0.0.1:49152}"
: "${OPENCODE_PASSWORD:?OPENCODE_PASSWORD required}"

events="$outdir/events.jsonl"
errlog="$outdir/client.stderr.log"
: >"$events"; : >"$errlog"

title="mace-a08-$label-$(date +%s)"
bun 'C:\Users\rebui\.dotfiles\script\agent.ts' opencode openrouter-free -- \
  --server "$server" run --format json --archived \
  --title "$title" \
  "Write a very detailed 1500-word essay about the history of computing, then stop." \
  >"$events" 2>"$errlog" &
pid=$!

# Wait for the session to appear and be busy, then interrupt it.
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

# Give the turn a moment to actually start, then interrupt.
sleep 5
if [ -n "$sid" ]; then
  echo "interrupt response: $(MSYS_NO_PATHCONV=1 opencode --server "$server" api post "/api/session/$sid/interrupt" 2>&1 | head -1)"
fi

set +e
wait "$pid"
rc=$?
set -e
echo "client exit=$rc"

# Final server-side state.
if [ -n "$sid" ]; then
  MSYS_NO_PATHCONV=1 opencode --server "$server" api get "/api/session/$sid" >"$outdir/server-session.json" 2>/dev/null || true
  cat "$outdir/server-session.json" | python -c 'import sys,json; d=json.load(sys.stdin).get("data",{}); print("final:", d.get("id"), "outcome=" + str(d.get("outcome")), d.get("time"))' 2>/dev/null || true
fi
echo "events=$events stderr=$errlog"
exit 0
