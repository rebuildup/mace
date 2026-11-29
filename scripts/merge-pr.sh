#!/usr/bin/env bash
# merge-pr.sh — guarded PR merge executor (OPS-02 / #53).
#
# Enforces, in order:
#   1. PR exists, is not a draft
#   2. head/base routing rules (check-pr-base.sh)
#   3. required CI checks all pass (gh pr checks)
#   4. release-x-y-z -> main requires --approve-release AND
#      MACE_RELEASE_APPROVED=<pr-number> in the environment, proving an
#      explicit human authorization for THIS pull request.
#
# Usage:
#   merge-pr.sh <pr-number> [--approve-release]
#
# Dry-run by default; pass --execute to perform the merge.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

pr=""
approve_release=0
execute=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --approve-release) approve_release=1; shift ;;
    --execute)         execute=1; shift ;;
    -*) echo "unknown flag: $1" >&2; exit 2 ;;
    *)  if [ -z "$pr" ]; then pr="$1"; else echo "unexpected arg: $1" >&2; exit 2; fi; shift ;;
  esac
done
[ -n "$pr" ] || { echo "usage: $0 <pr-number> [--approve-release] [--execute]" >&2; exit 2; }

json="$(gh pr view "$pr" --json number,state,isDraft,baseRefName,headRefName,mergeable)"
state="$(jq -r .state <<<"$json")"
is_draft="$(jq -r .isDraft <<<"$json")"
base="$(jq -r .baseRefName <<<"$json")"
head="$(jq -r .headRefName <<<"$json")"

[ "$state" = "OPEN" ] || { echo "REJECT: PR #$pr state=$state" >&2; exit 1; }
if [ "$is_draft" = "true" ]; then
  echo "REJECT: PR #$pr is a draft" >&2
  exit 1
fi

"$SCRIPT_DIR/check-pr-base.sh" --head "$head" --base "$base"

# CI must be green.
if ! gh pr checks "$pr" >/dev/null 2>&1; then
  echo "REJECT: PR #$pr has failing or pending checks" >&2
  exit 1
fi

# release -> main needs explicit per-PR human authorization.
if [[ "$head" =~ ^release-[0-9]+-[0-9]+-[0-9]+$ ]] && [ "$base" = "main" ]; then
  if [ "$approve_release" -ne 1 ] || [ "${MACE_RELEASE_APPROVED:-}" != "$pr" ]; then
    echo "REJECT: release PR #$pr -> main requires --approve-release and MACE_RELEASE_APPROVED=$pr" >&2
    exit 1
  fi
  echo "release authorization confirmed for PR #$pr"
fi

if [ "$execute" -ne 1 ]; then
  echo "DRY-RUN: all guards passed for PR #$pr ($head -> $base). Re-run with --execute to merge."
  exit 0
fi

gh pr merge "$pr" --merge
