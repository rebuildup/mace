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
# Rows that share the same date keep their original relative order, and the
# rows are reproduced byte for byte.
store_read() {
  local file
  local count
  local tab
  tab=$'\t'
  file="$(store_path)"
  [ -f "$file" ] || return 0
  count="$(awk 'END { print NR }' "$file")"
  # Every row is prefixed with its original line number, which is used as the
  # tie-breaker of the sort: rows with the same date therefore stay in file
  # order without relying on sort itself being stable. The prefix is removed
  # again afterwards, so the rows themselves are copied through untouched.
  awk -v n="$count" 'BEGIN { for (i = 1; i <= n; i++) printf "%012d\n", i }' \
    | paste -d "$tab" - "$file" \
    | LC_ALL=C sort -t "$tab" -k2,2 -k1,1 \
    | cut -f2-
}
