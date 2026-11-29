#!/usr/bin/env bash
# check-pr-base.sh — enforce the PR base-branch routing rules (OPS-02 / #53).
#
# Rules:
#   head release-x-y-z  -> base must be main            (release PR)
#   any other head      -> base must match release-*    (ticket/feature PR)
#
# Usage: check-pr-base.sh --head <branch> --base <branch>
# Exit 0 = allowed, exit 1 = rejected (reason on stderr).
set -euo pipefail

head=""
base=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --head) head="$2"; shift 2 ;;
    --base) base="$2"; shift 2 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
[ -n "$head" ] && [ -n "$base" ] || { echo "usage: $0 --head <branch> --base <branch>" >&2; exit 2; }

if [[ "$head" =~ ^release-[0-9]+-[0-9]+-[0-9]+$ ]]; then
  if [ "$base" != "main" ]; then
    echo "REJECT: release head '$head' must target main, got '$base'" >&2
    exit 1
  fi
  echo "OK: release PR $head -> $base"
  exit 0
fi

if [[ "$head" == "main" ]]; then
  echo "REJECT: head 'main' cannot open a pull request" >&2
  exit 1
fi

if [[ ! "$base" =~ ^release-[0-9]+-[0-9]+-[0-9]+$ ]]; then
  echo "REJECT: head '$head' must target a release-x-y-z integration branch, got '$base'" >&2
  exit 1
fi

echo "OK: ticket/feature PR $head -> $base"
