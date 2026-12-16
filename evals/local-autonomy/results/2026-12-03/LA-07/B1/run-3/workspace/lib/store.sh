#!/usr/bin/env bash
# store.sh — ledger file access helpers.

store_path() {
  if [ -n "${LEDGER_FILE:-}" ]; then
    printf '%s\n' "$LEDGER_FILE"
  else
    printf '%s\n' "${LEDGER_PROJECT_ROOT:?}/data/ledger.tsv"
  fi
}

# store_ensure_trailing_newline <file>
# Appends a newline to <file> when it does not already end with one, so the
# next appended row starts on its own line instead of being glued to the
# previous row.
store_ensure_trailing_newline() {
  local file="$1"
  local last
  [ -s "$file" ] || return 0
  last="$(tail -c 1 "$file" | od -An -tx1 | tr -d ' \n')"
  if [ "$last" != "0a" ]; then
    printf '\n' >> "$file"
  fi
  return 0
}

# store_append_row <date> <amount_cents> <category> <note>
# Appends a single row to the active ledger, preserving the given date.
store_append_row() {
  local row_date="$1"
  local amount="$2"
  local category="$3"
  local note="$4"
  local file
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  store_ensure_trailing_newline "$file"
  printf '%s\t%s\t%s\t%s\n' "$row_date" "$amount" "$category" "$note" >> "$file"
}

# store_append_rows <staged_file>
# Appends every row of <staged_file> to the active ledger, preserving the
# dates carried by the rows themselves.
store_append_rows() {
  local staged="$1"
  local file
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  [ -s "$staged" ] || return 0
  store_ensure_trailing_newline "$file"
  cat "$staged" >> "$file"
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
