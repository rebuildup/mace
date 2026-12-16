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

# store_read_sorted — print the ledger rows ordered by date (ascending).
# Rows that share a date keep their original relative order.
store_read_sorted() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    # Each row is prefixed with its original line number so `sort` can break
    # date ties by file position. That keeps the ordering stable without
    # relying on a non-POSIX `sort -s`.
    nl -ba -w1 -s $'\t' "$file" \
      | LC_ALL=C sort -t $'\t' -k2,2 -k1,1n \
      | cut -f2-
  fi
}
