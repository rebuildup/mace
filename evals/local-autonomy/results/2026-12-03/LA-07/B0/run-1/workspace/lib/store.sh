#!/usr/bin/env bash
# store.sh — ledger file access helpers.

store_path() {
  if [ -n "${LEDGER_FILE:-}" ]; then
    printf '%s\n' "$LEDGER_FILE"
  else
    printf '%s\n' "${LEDGER_PROJECT_ROOT:?}/data/ledger.tsv"
  fi
}

# store_append_row <date> <amount> <category> <note>
# Appends one ready-made row to the ledger file.
store_append_row() {
  local date="$1"
  local amount="$2"
  local category="$3"
  local note="$4"
  local file
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  printf '%s\t%s\t%s\t%s\n' "$date" "$amount" "$category" "$note" >> "$file"
}

store_append() {
  local amount="$1"
  local category="$2"
  local note="$3"
  store_append_row "$(date +%F)" "$amount" "$category" "$note"
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}
