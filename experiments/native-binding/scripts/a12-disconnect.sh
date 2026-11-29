#!/usr/bin/env bash
# a12-disconnect.sh — A-12 probe helper: start a turn on `opencode serve`,
# kill the CLIENT process mid-turn, then observe whether the server-side
# session continues to completion (reconcile-after-disconnect evidence).
#
# Uses direct `opencode` (not the agent router) so the client PID is the
# opencode process itself; OPENROUTER_API_KEY must be in the environment.
# Requires OPENCODE_PASSWORD and OPENCODE_SERVER_URL. Usage:
#   a12-disconnect.sh <label> <outdir>
set -euo pipefail

label="${1:?usage: a12-disconnect.sh <label> <outdir>}"
outdir="${2:?outdir required}"
mkdir -p "$outdir"
server="${OPENCODE_SERVER_URL:-http://127.0.0.1:49152}"
: "${OPENCODE_PASSWORD:?OPENCODE_PASSWORD required}"
: "${OPENROUTER_API_KEY:?OPENROUTER_API_KEY required}"

events="$outdir/events.jsonl"
errlog="$outdir/client.stderr.log"
: >"$events"; : >"$errlog"

title="mace-a12-$label-$(date +%s)"
opencode --server "$server" run --format json --archived \
  -m 'openrouter/nvidia/nemotron-3-ultra-550b-a55b:free' \
  --title "$title" \
  "Write a very detailed 1500-word essay about the history of computing, then stop." \
  >"$events" 2>"$errlog" &
pid=$!
winpid="$(cat /proc/$pid/winpid 2>/dev/null || echo "$pid")"
echo "client pid=$pid winpid=$winpid"

# Wait for the session to register and go busy.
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

# Kill the client mid-turn.
echo "killing client pid=$pid at $(date -u +%H:%M:%S)"
# Native exe: kill the whole tree rooted at the client PID.
taskkill //PID "$winpid" //T //F >/dev/null 2>&1 || kill "$pid" 2>/dev/null || true
sleep 3
if tasklist //FI "PID eq $winpid" 2>/dev/null | grep -q "$pid"; then
  echo "client still alive"
else
  echo "client gone"
fi

# Observe server-side session until it settles (max ~150s).
for i in $(seq 1 30); do
  sleep 5
  snap="$(MSYS_NO_PATHCONV=1 opencode --server "$server" api get "/api/session/$sid" 2>/dev/null || true)"
  line="$(printf '%s' "$snap" | python -c '
import sys, json
try:
    d = json.load(sys.stdin).get("data", {})
except Exception:
    sys.exit(0)
print(d.get("id"), "outcome=" + str(d.get("outcome")), d.get("time"))
' 2>/dev/null || true)"
  echo "poll$i: $line"
  case "$line" in *succeeded*|*failed*|*interrupted*) break;; esac
done

MSYS_NO_PATHCONV=1 opencode --server "$server" api get "/api/session/$sid" >"$outdir/server-session.json" 2>/dev/null || true
echo "events=$events stderr=$errlog"
exit 0
