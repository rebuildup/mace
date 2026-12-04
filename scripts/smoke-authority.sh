#!/usr/bin/env bash
# Per-OS authority install/service smoke (#313, #314).
#
# Runs the real CLI lifecycle in a throwaway project directory:
#   dry-run install -> apply install -> service-provided ensure ->
#   hook -> RPC (marker list) -> uninstall -> artifact gone.
#
# On Linux/macOS the OS service is expected to publish the endpoint by
# itself (systemd `enable --now` / launchd RunAtLoad), so `authority
# status` must report running BEFORE any client-side ensure runs — this
# is what proves the autostart path, not the on-demand fallback. Windows
# install only writes the Startup-folder launcher, so the first client
# call must spawn the authority on demand.
#
# Usage: scripts/smoke-authority.sh <path-to-mace-binary>
set -euo pipefail

MACE="${1:?usage: smoke-authority.sh <path-to-mace-binary>}"
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) OS=windows ;;
  Darwin)               OS=macos ;;
  Linux)                OS=linux ;;
  *) echo "unsupported OS: $(uname -s)" >&2; exit 2 ;;
esac

[ -f "$MACE.exe" ] && MACE="$MACE.exe"
MACE="$(cd "$(dirname "$MACE")" && pwd)/$(basename "$MACE")"

WORK="$(mktemp -d)"
cd "$WORK"
cleanup() {
  # Windows has no service stop path; the launcher is file-only and the
  # on-demand authority we spawned must be killed explicitly.
  if [ "$OS" = windows ]; then
    taskkill //F //IM mace.exe >/dev/null 2>&1 || true
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT

step() { printf '\n=== %s ===\n' "$*"; }
fail() { echo "SMOKE FAIL: $*" >&2; exit 1; }

step "platform: $OS (workdir $WORK)"
"$MACE" --version || fail "--version"

step "authority install --dry-run"
"$MACE" --json authority install --dry-run > dry.json || fail "dry-run install"
jq -e '.dry_run == true and (.kind | type == "string")' dry.json >/dev/null \
  || fail "dry-run output unexpected: $(cat dry.json)"
echo "kind=$(jq -r .kind dry.json) definition=$(jq -r .definition dry.json)"

step "authority install"
"$MACE" --json authority install > install.json || fail "install"
jq -e '.installed == true' install.json >/dev/null \
  || fail "install output unexpected: $(cat install.json)"

step "service artifact + manager probe"
case "$OS" in
  linux)
    UNIT_GLOB="$HOME"/.config/systemd/user/mace-authority-*.service
    UNIT_FILE="$(ls $UNIT_GLOB 2>/dev/null | head -1)" || true
    [ -n "${UNIT_FILE:-}" ] || fail "no systemd user unit written"
    UNIT_NAME="$(basename "$UNIT_FILE" .service)"
    echo "unit=$UNIT_FILE"
    grep -q 'authority serve' "$UNIT_FILE" || fail "unit missing serve ExecStart"
    ENABLED="$(systemctl --user is-enabled "$UNIT_NAME" 2>&1 || true)"
    [ "$ENABLED" = "enabled" ] || fail "systemctl is-enabled=$ENABLED"
    ;;
  macos)
    PLIST_GLOB="$HOME"/Library/LaunchAgents/dev.mace.authority-*.plist
    PLIST_FILE="$(ls $PLIST_GLOB 2>/dev/null | head -1)" || true
    [ -n "${PLIST_FILE:-}" ] || fail "no LaunchAgent plist written"
    LABEL="$(basename "$PLIST_FILE" .plist)"
    echo "plist=$PLIST_FILE label=$LABEL"
    grep -q 'authority' "$PLIST_FILE" || fail "plist missing serve args"
    launchctl print "gui/$(id -u)/$LABEL" >/dev/null 2>&1 \
      || fail "launchctl print gui/$(id -u)/$LABEL failed (service not loaded)"
    ;;
  windows)
    STARTUP="$(cygpath -u "$APPDATA" 2>/dev/null || echo "$APPDATA")/Microsoft/Windows/Start Menu/Programs/Startup"
    VBS_FILE="$(ls "$STARTUP"/MaceAuthority-*.vbs 2>/dev/null | head -1)" || true
    [ -n "${VBS_FILE:-}" ] || fail "no Startup launcher written under $STARTUP"
    echo "launcher=$VBS_FILE"
    grep -qi 'authority' "$VBS_FILE" || fail "launcher missing serve args"
    ;;
esac

step "authority status (service must already serve on linux/macos)"
ok=""
for _ in $(seq 1 30); do
  "$MACE" --json authority status > status.json 2>/dev/null || true
  if [ "$(jq -r '.running // false' status.json 2>/dev/null)" = "true" ]; then
    ok=1; break
  fi
  # Windows install never starts the authority; give clients a chance to
  # spawn on demand only after the platform check below.
  if [ "$OS" = windows ]; then break; fi
  sleep 1
done
if [ -n "$ok" ]; then
  echo "service-provided authority: $(jq -c '{running,pid,port}' status.json)"
else
  [ "$OS" = windows ] || fail "authority not running after install (service did not start it)"
fi

if [ "$OS" = windows ]; then
  step "on-demand ensure (windows install is file-only)"
  "$MACE" --json authority ensure > ensure.json || fail "ensure"
  jq -e '.running == true' ensure.json >/dev/null \
    || fail "ensure output unexpected: $(cat ensure.json)"
  "$MACE" --json authority status > status.json || fail "status"
  jq -e '.running == true' status.json >/dev/null || fail "status not running"
fi

step "hook session-start"
echo '{}' | "$MACE" hook session-start > hook.json || fail "hook session-start"
jq -e 'type == "object"' hook.json >/dev/null || fail "hook output not JSON: $(cat hook.json)"

step "marker list (real RPC)"
"$MACE" --json marker list > markers.json || fail "marker list"
jq -e 'type == "object" or type == "array"' markers.json >/dev/null \
  || fail "marker list output unexpected: $(cat markers.json)"

step "authority uninstall"
"$MACE" --json authority uninstall > uninstall.json || fail "uninstall"
jq -e '.uninstalled == true' uninstall.json >/dev/null \
  || fail "uninstall output unexpected: $(cat uninstall.json)"

step "post-uninstall state"
"$MACE" --json authority status > status2.json || fail "status after uninstall"
jq -e '.service.installed == false' status2.json >/dev/null \
  || fail "service still reported installed: $(cat status2.json)"
case "$OS" in
  linux)
    [ ! -e "$UNIT_FILE" ] || fail "unit file still present: $UNIT_FILE"
    systemctl --user is-enabled "$UNIT_NAME" >/dev/null 2>&1 \
      && fail "unit still enabled: $UNIT_NAME"
    ;;
  macos)
    [ ! -e "$PLIST_FILE" ] || fail "plist still present: $PLIST_FILE"
    if launchctl print "gui/$(id -u)/$LABEL" >/dev/null 2>&1; then
      fail "launchd job still loaded: $LABEL"
    fi
    ;;
  windows)
    [ ! -e "$VBS_FILE" ] || fail "launcher still present: $VBS_FILE"
    ;;
esac

step "PASS ($OS)"
