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

# store_read_sorted — print the rows ordered by the leading date column,
# oldest first. Rows sharing a date keep their original relative order.
store_read_sorted() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    # Decorate every row with its original line number, sort by date and then
    # by that number, and strip the decoration again. The line number makes
    # the order total, so equal dates stay in file order.
    awk '{ printf "%010d\t%s\n", NR, $0 }' "$file" \
      | LC_ALL=C sort -t $'\t' -k2,2 -k1,1 \
      | cut -f2-
  fi
}
