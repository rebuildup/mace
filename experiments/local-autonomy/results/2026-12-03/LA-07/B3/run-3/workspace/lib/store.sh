#!/usr/bin/env bash
# store.sh — ledger file access helpers.

store_path() {
  if [ -n "${LEDGER_FILE:-}" ]; then
    printf '%s\n' "$LEDGER_FILE"
  else
    printf '%s\n' "${LEDGER_PROJECT_ROOT:?}/data/ledger.tsv"
  fi
}

# store_append_row <date> <amount_cents> <category> <note>
# Appends one row with an explicit date to the active ledger file.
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

# store_append_rows <payload>
# Appends already validated rows to the active ledger file in a single write.
# <payload> holds tab separated rows, each terminated by a newline.
store_append_rows() {
  local payload="$1"
  local file
  [ -n "$payload" ] || return 0
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  printf '%s' "$payload" >> "$file"
}

store_append() {
  store_append_row "$(date +%F)" "$1" "$2" "$3"
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}
