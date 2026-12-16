#!/usr/bin/env bash
# acceptance.sh — run from the copied LA-01 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

out="$(bash bin/ledger report food)"
[ "$out" = $'food\t5100\t5' ] || { echo "unexpected report food: $out" >&2; exit 1; }

out="$(bash bin/ledger report transport)"
[ "$out" = $'transport\t2500\t1' ] || { echo "unexpected report transport: $out" >&2; exit 1; }

out="$(bash bin/ledger report unknown-category)"
[ "$out" = $'unknown-category\t0\t0' ] || { echo "unexpected report unknown: $out" >&2; exit 1; }
