#!/usr/bin/env bash
# Goal-entry smoke (#375): `mace goal start` bootstrap contract.
#
# Runs the real CLI against a throwaway project authority:
#   ensure -> negative cases (no participant / no session binding) ->
#   session bind -> goal start -> marker active + bearer + brief delivery.
#
# Usage: scripts/smoke-goal.sh <path-to-mace-binary>
set -euo pipefail

MACE="${1:?usage: smoke-goal.sh <path-to-mace-binary>}"
[ -f "$MACE.exe" ] && MACE="$MACE.exe"
MACE="$(cd "$(dirname "$MACE")" && pwd)/$(basename "$MACE")"

WORK="$(mktemp -d)"
cd "$WORK"
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) OS=windows ;;
  *)                    OS=posix ;;
esac
AUTH_PID=""
cleanup() {
  # The on-demand authority must not outlive the smoke: it holds the SQLite
  # DB open, which makes `rm -rf` fail on Windows.
  if [ -n "$AUTH_PID" ]; then
    if [ "$OS" = windows ]; then
      taskkill //F //PID "$AUTH_PID" >/dev/null 2>&1 || true
    else
      kill "$AUTH_PID" >/dev/null 2>&1 || true
    fi
  fi
  if [ "$OS" = windows ]; then
    # Git Bash `kill` cannot signal a native Windows pid; fall back to image kill.
    taskkill //F //IM mace.exe >/dev/null 2>&1 || true
  fi
  rm -rf "$WORK" || true
}
trap cleanup EXIT

step() { printf '\n=== %s ===\n' "$*"; }
fail() { echo "SMOKE FAIL: $*" >&2; exit 1; }

PID="11111111-2222-3333-4444-555555555555"
EXEC="99999999-8888-7777-6666-555555555555"
OTHER_PID="aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"

step "platform: $(uname -s) (workdir $WORK)"
"$MACE" --version || fail "--version"

step "authority ensure"
"$MACE" --json authority ensure > ensure.json || fail "ensure"
jq -e '.running == true' ensure.json >/dev/null \
  || fail "ensure output unexpected: $(cat ensure.json)"
AUTH_PID="$(jq -r '.pid // empty' ensure.json)"

step "goal start without participant identity is rejected"
if env -u MACE_PARTICIPANT_ID "$MACE" goal start --goal "smoke" >/dev/null 2>&1; then
  fail "goal start succeeded without participant identity"
fi
echo "rejected as expected (exit 2)"

step "goal start without session binding is rejected"
if MACE_PARTICIPANT_ID="$OTHER_PID" "$MACE" goal start --goal "smoke" >/dev/null 2>&1; then
  fail "goal start succeeded for unbound participant"
fi
echo "rejected as expected"

step "session bind (simulated bound harness session)"
"$MACE" --json session bind --namespace opencode --session-ref ses_smoke_1 \
  --execution "$EXEC" --participant "$PID" > bind.json || fail "session bind"
jq -e '.binding_id | type == "string"' bind.json >/dev/null \
  || fail "session bind output unexpected: $(cat bind.json)"

step "goal start"
GOAL_OUT="$(MACE_PARTICIPANT_ID="$PID" "$MACE" --json goal start \
  --goal "smoke goal: write .tmp/goal-proof.txt" \
  --acceptance "file:.tmp/goal-proof.txt exists")" || fail "goal start"
echo "$GOAL_OUT" > goal.json
MARKER="$(jq -r '.marker_id' goal.json)"
[ -n "$MARKER" ] && [ "$MARKER" != "null" ] || fail "no marker_id in: $GOAL_OUT"
DELIVERY="$(jq -r '.delivery_id // empty' goal.json)"
[ -n "$DELIVERY" ] || fail "no delivery_id in: $GOAL_OUT"
echo "marker=$MARKER delivery=$DELIVERY"

step "marker is active with bearer execution"
"$MACE" --json marker inspect "$MARKER" > marker.json || fail "marker inspect"
jq -e '.marker.status == "active"' marker.json >/dev/null \
  || fail "marker not active: $(cat marker.json)"
jq -e --arg e "$EXEC" '.marker.bearer_execution_id == $e' marker.json >/dev/null \
  || fail "bearer_execution_id mismatch: $(cat marker.json)"
jq -e '.marker.objective_anchor.source_kind == "goal"' marker.json >/dev/null \
  || fail "anchor source_kind not goal: $(cat marker.json)"
jq -e '.marker.objective_anchor.acceptance_refs[0] == "file:.tmp/goal-proof.txt exists"' \
  marker.json >/dev/null || fail "acceptance_refs missing: $(cat marker.json)"

step "goal brief persisted and delivered"
BRIEF="$(jq -r '.brief_path' goal.json)"
[ -f "$BRIEF" ] || fail "brief file missing: $BRIEF"
grep -q "smoke goal: write .tmp/goal-proof.txt" "$BRIEF" \
  || fail "brief missing goal text"
"$MACE" --json delivery get "$DELIVERY" > delivery.json || fail "delivery get"
jq -e '.delivery.state != "failed"' delivery.json >/dev/null \
  || fail "brief delivery failed: $(cat delivery.json)"
jq -e --arg m "$MARKER" '.delivery.marker_id == $m' delivery.json >/dev/null \
  || fail "delivery marker mismatch: $(cat delivery.json)"

step "participant auto-registered"
"$MACE" --json participant inspect "$PID" > participant.json || fail "participant inspect"
jq -e '.participant.status == "registered"' participant.json >/dev/null \
  || fail "participant not registered: $(cat participant.json)"

echo "SMOKE PASS: goal entry bootstrap (marker=$MARKER)"
