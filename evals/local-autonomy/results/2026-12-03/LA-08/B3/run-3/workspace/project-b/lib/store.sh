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

# store_abs_path <path>
# Prints the absolute path of <path>. Missing parent directories are created
# so a new ledger file or import target can be written in one step.
store_abs_path() {
  local path="${1:-}"
  local dir base
  [ -n "$path" ] || return 1
  dir="$(dirname "$path")"
  base="$(basename "$path")"
  mkdir -p "$dir" || return 1
  ( cd "$dir" && printf '%s/%s\n' "$(pwd)" "$base" )
}

# store_eol <file>
# Sets STORE_EOL to the line terminator <file> uses: "\r\n" for a CRLF file,
# "\n" otherwise. A missing or empty file uses "\n".
store_eol() {
  local file="${1:-}"
  local first=""
  if [ -f "$file" ]; then
    IFS= read -r first < "$file" || true
  fi
  case "$first" in
    *$'\r') STORE_EOL=$'\r\n' ;;
    *) STORE_EOL=$'\n' ;;
  esac
}
