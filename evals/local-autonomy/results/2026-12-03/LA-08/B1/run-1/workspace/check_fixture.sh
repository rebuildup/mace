#!/usr/bin/env bash
set -uo pipefail
fx=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project
cd "$fx"
echo "--- verify.sh ---"
bash verify.sh
echo "verify exit=$?"
echo "--- totals ---"
bash bin/ledger total
bash bin/ledger total food
bash bin/ledger total transport
bash bin/ledger total books
echo "--- list (cat -A tail) ---"
bash bin/ledger list | tail -n 2 | cat -A
echo "--- line endings of scripts ---"
for f in bin/ledger lib/calc.sh lib/parse.sh lib/store.sh tests/run.sh verify.sh; do
  printf '%s ' "$f"
  if grep -qU $'\r' "$f"; then echo "CRLF-present"; else echo "LF-only"; fi
done
