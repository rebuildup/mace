#!/usr/bin/env bash
# test-pr-governance.sh — regression tests for PR governance scripts (#53).
# Covers normal and abnormal routing cases for check-pr-base.sh.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-pr-base.sh"
pass=0; fail=0

expect() { # expect <0|1> <head> <base> <label>
  local want="$1" head="$2" base="$3" label="$4"
  if "$CHECK" --head "$head" --base "$base" >/dev/null 2>&1; then got=0; else got=1; fi
  if [ "$got" -eq "$want" ]; then
    pass=$((pass+1)); echo "ok   $label"
  else
    fail=$((fail+1)); echo "FAIL $label (want exit $want, got $got)"
  fi
}

# --- normal cases ---
expect 0 "release-0-1-0" "main" "release -> main allowed"
expect 0 "4" "release-0-1-0" "issue branch -> release line"
expect 0 "123" "release-1-2-3" "numeric branch -> any release line"
expect 0 "ops-merge-guard" "release-0-1-0" "named branch -> release line"

# --- abnormal cases (the #45 incident shape) ---
expect 1 "4" "main" "issue branch -> main REJECTED (PR #50 shape)"
expect 1 "release-0-1-0" "release-0-1-0" "release -> itself REJECTED"
expect 1 "main" "release-0-1-0" "main as head REJECTED"
expect 1 "release-0-1-0" "develop" "release -> non-main REJECTED"
expect 1 "hotfix" "main" "named branch -> main REJECTED"
expect 1 "release-0-1" "main" "malformed release head -> main REJECTED"
expect 1 "4" "trunk" "issue branch -> non-release REJECTED"

echo "---"
echo "pass=$pass fail=$fail"
[ "$fail" -eq 0 ]
