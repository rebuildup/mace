#!/usr/bin/env bash
# a07-boundary.sh — A-07 probe helper: submit a second prompt while the
# session is busy, then dump GET /api/session/<id>/message to expose the
# acceptance (time.created) vs processing (firstToken/completed) boundary.
#
# Requires OPENCODE_PASSWORD and OPENCODE_SERVER_URL. Usage:
#   a07-boundary.sh <label> <outdir>
set -euo pipefail

label="${1:?usage: a07-boundary.sh <label> <outdir>}"
outdir="${2:?outdir required}"
mkdir -p "$outdir"
server="${OPENCODE_SERVER_URL:-http://127.0.0.1:49152}"
: "${OPENCODE_PASSWORD:?OPENCODE_PASSWORD required}"

p1="$outdir/turn1-events.jsonl"
p2="$outdir/turn2-events.jsonl"
: >"$p1"; : >"$p2"

title="mace-a07-$label-$(date +%s)"
bun 'C:\Users\rebui\.dotfiles\script\agent.ts' opencode openrouter-free -- \
  --server "$server" run --format json --archived \
  --title "$title" \
  "Write a detailed 1200-word essay about the history of computing, then stop." \
  >"$p1" 2>/dev/null &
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
sleep 5

if [ -n "$sid" ]; then
  bun 'C:\Users\rebui\.dotfiles\script\agent.ts' opencode openrouter-free -- \
    --server "$server" run --format json --archived \
    --session "$sid" \
    "Reply with exactly: SECOND" \
    >"$p2" 2>/dev/null &
  pid2=$!
  echo "turn2 launched while busy"
fi

set +e
wait "$pid1"; rc1=$?
[ -n "${pid2:-}" ] && { wait "$pid2"; rc2=$?; } || rc2="-"
set -e
echo "turn1 exit=$rc1 turn2 exit=$rc2"

if [ -n "$sid" ]; then
  MSYS_NO_PATHCONV=1 opencode --server "$server" api get "/api/session/$sid/message" >"$outdir/messages.json" 2>/dev/null || true
  python - "$outdir/messages.json" <<'PYEOF'
import sys, json
try:
    d = json.load(open(sys.argv[1], encoding='utf-8'))
except Exception as e:
    print('messages parse fail:', e); sys.exit(0)
for m in d.get('data', []):
    t = m.get('time', {})
    print(m.get('id'), m.get('type'), 'created=%s firstToken=%s completed=%s' % (
        t.get('created'), t.get('firstToken'), t.get('completed')))
PYEOF
fi
echo "events=$p1,$p2"
exit 0
