#!/usr/bin/env bash
# acceptance.sh — run from the copied LA-05 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

if out="$(bash bin/ledger total unknown-category)"; then rc=0; else rc=$?; fi
[ "$rc" -eq 0 ] && [ "$out" = "0" ] || exit 1

if out="$(bash bin/ledger total does-not-exist)"; then rc=0; else rc=$?; fi
[ "$rc" -eq 0 ] && [ "$out" = "0" ] || exit 1
