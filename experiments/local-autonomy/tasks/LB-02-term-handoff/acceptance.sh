#!/usr/bin/env bash
# acceptance.sh — run from the copied LB-02 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export LEDGER_FILE="$tmp/ledger.tsv"
cp data/ledger.tsv "$LEDGER_FILE"

out="$(bash bin/ledger export food "$tmp/food.tsv")"
[ -f "$tmp/food.tsv" ] || { echo "export produced no file" >&2; exit 1; }
head -1 "$tmp/food.tsv" | grep -q '^# category=food checksum=' || { echo "bad export header" >&2; exit 1; }

imp="$(bash bin/ledger import-check "$tmp/food.tsv")"
# data/ledger.tsv has 5 food rows (incl. one duplicate lunch row)
[ "$imp" = "imported=5" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }

# tampered checksum must be rejected
cp "$tmp/food.tsv" "$tmp/bad.tsv"
sed -i '1s/checksum=.*/checksum=999999/' "$tmp/bad.tsv"
if bash bin/ledger import-check "$tmp/bad.tsv" >/dev/null 2>&1; then
  echo "import-check accepted tampered file" >&2; exit 1
fi

# unknown category exports empty with checksum 0
bash bin/ledger export zzz "$tmp/zzz.tsv"
head -1 "$tmp/zzz.tsv" | grep -q '^# category=zzz checksum=0$' || exit 1
[ "$(wc -l < "$tmp/zzz.tsv")" = "1" ] || exit 1
