#!/usr/bin/env bash
# acceptance.sh — run from the copied LA-04 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

bash bin/ledger list | awk -F '\t' 'NR > 1 && $1 < prev { exit 1 } { prev = $1 }'

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp data/ledger.tsv "$tmp/ledger.tsv"
export LEDGER_FILE="$tmp/ledger.tsv"
before="$(wc -l < "$tmp/ledger.tsv")"

if bash bin/ledger add 100 $'bad\tcat' note >/dev/null 2>&1; then
  echo "add accepted tab in category" >&2
  exit 1
fi
if bash bin/ledger add 100 food $'bad\tnote' >/dev/null 2>&1; then
  echo "add accepted tab in note" >&2
  exit 1
fi
after="$(wc -l < "$tmp/ledger.tsv")"
[ "$before" = "$after" ] || { echo "rejected add changed ledger" >&2; exit 1; }

bash bin/ledger add 100 food ok >/dev/null
[ "$(wc -l < "$tmp/ledger.tsv")" = "$((before + 1))" ] || exit 1
