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

# store_prepare_append
# Makes the active ledger ready for an append: its directory exists and its
# last row is newline terminated. A ledger whose last row misses its newline
# would otherwise swallow the first appended row.
store_prepare_append() {
  local file last_byte
  file="$(store_path)"
  mkdir -p "$(dirname "$file")" || return 1
  if [ -s "$file" ]; then
    last_byte="$(tail -c 1 "$file" 2>/dev/null || true)"
    if [ -n "$last_byte" ]; then
      printf '\n' >> "$file" || return 1
    fi
  fi
  return 0
}

# store_append_row <row> [terminator]
# Appends one row to the active ledger. The row is written verbatim, so a row
# that carries its own CRLF terminator keeps the ledger's line endings.
store_append_row() {
  local row="$1"
  local term="${2:-$'\n'}"
  local file
  file="$(store_path)"
  printf '%s%s' "$row" "$term" >> "$file"
}

# abs_path <path>
# The absolute form of <path> when its directory exists, the path itself
# otherwise.
abs_path() {
  local path="$1" dir base
  dir="$(dirname "$path")"
  base="$(basename "$path")"
  if [ -d "$dir" ]; then
    printf '%s/%s\n' "$(cd "$dir" && pwd)" "$base"
  else
    printf '%s\n' "$path"
  fi
}

# same_path <a> <b>
# True when both arguments name the same file.
same_path() {
  [ "$(abs_path "$1")" = "$(abs_path "$2")" ]
}
