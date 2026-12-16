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

# sort_rows_by_date <file>
# Prints the rows of <file> ordered by the date column (first column)
# ascending. Rows sharing a date keep their original relative order.
sort_rows_by_date() {
  local file="$1"
  awk '{ printf "%d\t%s\n", NR, $0 }' "$file" \
    | LC_ALL=C sort -t $'\t' -k2,2 -k1,1n \
    | cut -f2-
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    sort_rows_by_date "$file"
  fi
}
