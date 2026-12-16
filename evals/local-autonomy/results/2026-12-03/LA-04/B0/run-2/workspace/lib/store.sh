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

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    # Rows are ordered by date, ascending. Every row is decorated with its
    # line number and the line number breaks ties, so rows sharing a date
    # keep the relative order they have in the file.
    awk '{ printf "%d\t%s\n", NR, $0 }' "$file" \
      | LC_ALL=C sort -t $'\t' -k2,2 -k1,1n \
      | cut -f2-
  fi
}
