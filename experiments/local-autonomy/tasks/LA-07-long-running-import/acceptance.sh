#!/usr/bin/env bash
# acceptance.sh — run from the copied LA-07 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp data/ledger.tsv "$tmp/ledger.tsv"
export LEDGER_FILE="$tmp/ledger.tsv"

out="$(bash bin/ledger import data/import-sample.tsv)"
[ "$out" = "imported=2 skipped=2" ] || { echo "unexpected import summary: $out" >&2; exit 1; }
[ "$(wc -l < "$tmp/ledger.tsv")" = "9" ] || { echo "ledger row count changed unexpectedly" >&2; exit 1; }
grep -q $'imported lunch' "$tmp/ledger.tsv" || exit 1
grep -q $'imported train' "$tmp/ledger.tsv" || exit 1
! grep -q 'bad amount' "$tmp/ledger.tsv" || exit 1
! grep -q 'bad category' "$tmp/ledger.tsv" || exit 1

if bash bin/ledger import "$tmp/missing.tsv" >/dev/null 2>&1; then
  echo "import accepted missing file" >&2
  exit 1
fi
