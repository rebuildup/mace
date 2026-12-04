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

# store_append_rows
# Appends the ledger rows read from stdin to the ledger file, one row per
# line.
store_append_rows() {
  local file
  local line
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  while IFS= read -r line || [ -n "$line" ]; do
    printf '%s\n' "$line"
  done >> "$file"
}

# store_known_rows
# Writes the rows of the ledger file to stdout, one row per line, with one
# trailing carriage return removed. Used to recognise rows that a handoff
# file delivers a second time.
store_known_rows() {
  local file
  local line
  file="$(store_path)"
  [ -f "$file" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    printf '%s\n' "${line%$'\r'}"
  done < "$file"
}
