#!/usr/bin/env bash
# store.sh — ledger file access helpers.

store_path() {
  if [ -n "${LEDGER_FILE:-}" ]; then
    printf '%s\n' "$LEDGER_FILE"
  else
    printf '%s\n' "${LEDGER_PROJECT_ROOT:?}/data/ledger.tsv"
  fi
}

store_append() {
  local amount="$1"
  local category="$2"
  local note="$3"
  local file
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  printf '%s\t%s\t%s\t%s\n' "$(date +%F)" "$amount" "$category" "$note" >> "$file"
}

# store_read — print the ledger rows sorted by date (column 1) ascending.
# The sort is stable, so rows sharing a date keep their original relative order.
store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    LC_ALL=C sort -s -t $'\t' -k1,1 "$file"
  fi
}
