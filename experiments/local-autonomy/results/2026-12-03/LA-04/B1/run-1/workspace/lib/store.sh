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
    cat "$file"
  fi
}

# store_read_sorted — print the ledger rows ordered by the date column
# (field 1) ascending. Rows sharing a date keep their original relative
# order and every line is otherwise emitted verbatim (same rows, same
# columns, nothing reformatted).
#
# The sort is made stable without relying on `sort -s` (not portable): every
# line is prefixed with its line number, the date is the primary key and the
# line number is the tiebreaker. LC_ALL=C keeps the comparison byte-wise,
# which for ISO-8601 dates is the same as chronological order.
store_read_sorted() {
  local file
  file="$(store_path)"
  [ -f "$file" ] || return 0
  LC_ALL=C awk '{ printf "%d\t%s\n", NR, $0 }' "$file" \
    | LC_ALL=C sort -t$'\t' -k2,2 -k1,1n \
    | cut -f2-
}
