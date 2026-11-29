#!/usr/bin/env bash
# a13-exclusivity.sh — A-13 probe helper: while a session is busy on
# `opencode serve`, submit a second prompt to the SAME session and observe
# whether input is queued, rejected, or interleaved.
#
# Requires OPENCODE_PASSWORD and OPENCODE_SERVER_URL. Usage:
#   a13-exclusivity.sh <label> <outdir>
set -euo pipefail

label="${1:?usage: a13-exclusivity.sh <label> <outdir>}"
outdir="${2:?outdir required}"
mkdir -p "$outdir"
server="${OPENCODE_SERVER_URL:-http://127.0.0.1:49152}"
: "${OPENCODE_PASSWORD:?OPENCODE_PASSWORD required}"

p1="$outdir/turn1-events.jsonl"
p2="$outdir/turn2-events.jsonl"
err1="$outdir/turn1.stderr.log"
err2="$outdir/turn2.stderr.log"
: >"$p1"; : >"$p2"; : >"$err1"; : >"$err2"

title="mace-a13-$label-$(date +%s)"
# Turn 1: long-running.
bun 'C:\Users\rebui\.dotfiles\script\agent.ts' opencode openrouter-free -- \
  --server "$server" run --format json --archived \
  --title "$title" \
  "Write a very detailed 1500-word essay about the history of computing, then stop." \
  >"$p1" 2>"$err1" &
pid1=$!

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
sleep 5   # let turn 1 get going

# Turn 2: second input to the SAME session while busy.
if [ -n "$sid" ]; then
  bun 'C:\Users\rebui\.dotfiles\script\agent.ts' opencode openrouter-free -- \
    --server "$server" run --format json --archived \
    --session "$sid" \
    "Reply with exactly: SECOND" \
    >"$p2" 2>"$err2" &
  pid2=$!
  echo "turn2 pid=$pid2 launched while turn1 busy"
fi

set +e
wait "$pid1"; rc1=$?
echo "turn1 client exit=$rc1"
if [ -n "${pid2:-}" ]; then
  wait "$pid2"; rc2=$?
  echo "turn2 client exit=$rc2"
fi
set -e

[ -n "$sid" ] && MSYS_NO_PATHCONV=1 opencode --server "$server" api get "/api/session/$sid" >"$outdir/server-session.json" 2>/dev/null || true
echo "events=$p1,$p2"
exit 0
