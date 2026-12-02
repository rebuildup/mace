#!/usr/bin/env bash
# acceptance.sh — run from the copied LA-06 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

expected=$'rows\t7\namount\t9100\ncategories\t3\noldest\t2024-01-03\nnewest\t2024-01-09'
out="$(bash bin/ledger stats)"
[ "$out" = "$expected" ] || { printf 'unexpected stats output:\n%s\n' "$out" >&2; exit 1; }
