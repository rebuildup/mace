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

# store_read — print the ledger rows ordered by date, oldest first.
store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    store_read_sorted < "$file"
  fi
}

# store_read_sorted — read TSV rows from stdin and print them ordered by the
# leading date column, oldest first. Rows sharing a date keep their original
# relative order. The original line number is used as a tiebreaker so the
# sort stays stable without depending on the non-POSIX `sort -s` option.
store_read_sorted() {
  awk -F '\t' '{ printf "%d\t%s\n", NR, $0 }' |
    LC_ALL=C sort -t $'\t' -k2,2 -k1,1n |
    cut -f2-
}
