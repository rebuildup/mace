#!/usr/bin/env bash
# store.sh — ledger file access helpers.

store_path() {
  if [ -n "${LEDGER_FILE:-}" ]; then
    printf '%s\n' "$LEDGER_FILE"
  else
    printf '%s\n' "${LEDGER_PROJECT_ROOT:?}/data/ledger.tsv"
  fi
}

# file_ensure_newline <file>
#
# Terminates the last row of <file> when it has no line break, so that an
# appended row cannot be swallowed by it.
file_ensure_newline() {
  local file="$1"

  [ -f "$file" ] || return 0
  [ -s "$file" ] || return 0
  if [ "$(tail -c 1 -- "$file" | wc -l)" -eq 0 ]; then
    printf '\n' >> "$file"
  fi
}

store_append() {
  local amount="$1"
  local category="$2"
  local note="$3"
  local file
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  file_ensure_newline "$file"
  printf '%s\t%s\t%s\t%s\n' "$(date +%F)" "$amount" "$category" "$note" >> "$file"
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}
