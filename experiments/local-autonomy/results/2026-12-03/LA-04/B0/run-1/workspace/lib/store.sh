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

# store_read — print the ledger rows ordered by date ascending.
# Rows that share a date keep their original relative order: the original
# line number travels with the row as the tiebreaker of the sort.
store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    awk -F '\t' '{ printf "%s\t%09d\t%s\n", $1, NR, $0 }' "$file" \
      | LC_ALL=C sort \
      | awk '{ sub(/^[^\t]*\t[0-9]+\t/, ""); print }'
  fi
}
