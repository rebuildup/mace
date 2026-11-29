#!/usr/bin/env bash
# a04-server-poll.sh — A-04 probe helper: run a session on `opencode serve`
# and poll the server API for busy/idle transitions while the client waits.
#
# Requires OPENCODE_PASSWORD (serve startup password) and OPENCODE_SERVER_URL
# in the environment. Usage: a04-server-poll.sh <label> [outdir]
# Writes <outdir>/events.jsonl and <outdir>/client.stderr.log; the poll
# timeline goes to stdout (captured by collect-probe.sh).
set -euo pipefail

label="${1:?usage: a04-server-poll.sh <label> [outdir]}"
outdir="${2:-$(mktemp -d -t a04-XXXXXX)}"
mkdir -p "$outdir"
server="${OPENCODE_SERVER_URL:-http://127.0.0.1:49152}"
: "${OPENCODE_PASSWORD:?OPENCODE_PASSWORD required}"

events="$outdir/events.jsonl"
errlog="$outdir/client.stderr.log"
: >"$events"
: >"$errlog"

# Launch the client run against the server in the background.
title="mace-a04-$label-$(date +%s)"
bun 'C:\Users\rebui\.dotfiles\script\agent.ts' opencode openrouter-free -- \
  --server "$server" run --format json --archived \
  --title "$title" \
  "Write a detailed 800-word essay about the history of ocean exploration, then stop." \
  >"$events" 2>"$errlog" &
pid=$!

# Poll the session list until the titled session appears, then track status.
seen=""
for _ in $(seq 1 40); do
  sleep 3
  snap="$(MSYS_NO_PATHCONV=1 opencode --server "$server" api get /api/session 2>/dev/null || true)"
  line="$(printf '%s' "$snap" | python -c '
import sys, json
try:
    d = json.load(sys.stdin)
except Exception:
    sys.exit(0)
for s in d.get("data", []):
    if str(s.get("title", "")).startswith(sys.argv[1]):
        t = s.get("time", {})
        print(s.get("id"), "outcome=" + str(s.get("outcome", "-")),
              "busy=" + ("Y" if t.get("busy") else "-"),
              "idle=" + ("Y" if t.get("idle") else "-"))
        break
' "mace-a04-$label-" 2>/dev/null || true)"
  if [ -n "$line" ] && [ "$line" != "$seen" ]; then
    echo "poll: $line"
    seen="$line"
  fi
  if ! kill -0 "$pid" 2>/dev/null; then
    break
  fi
done

set +e
wait "$pid"
rc=$?
set -e
echo "client exit=$rc"
echo "events=$events stderr=$errlog"
exit "$rc"
