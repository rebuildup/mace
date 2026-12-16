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

# store_append_rows <file-with-rows>
# Appends the rows held in <file-with-rows> to the active ledger with a
# single write, so that an interrupted run cannot leave a half written row
# behind.
store_append_rows() {
  local src="$1"
  local file
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  cat "$src" >> "$file"
}

# store_prepare_append <file>
# Makes sure the ledger ends with a line terminator, so that an appended row
# cannot be swallowed by the last row of the ledger.
store_prepare_append() {
  local file="$1"
  local last
  [ -f "$file" ] || return 0
  [ -s "$file" ] || return 0
  last="$(tail -c 1 "$file")"
  if [ -n "$last" ]; then
    printf '\n' >> "$file"
  fi
  return 0
}

# store_abs_path <path>
# Prints the absolute path of <path>. Symbolic links are not resolved, the
# parent directory is resolved when it exists.
store_abs_path() {
  local path="$1"
  local dir
  local base
  case "$path" in
    /*) ;;
    *) path="$PWD/$path" ;;
  esac
  dir="$(dirname "$path")"
  base="$(basename "$path")"
  if dir="$(cd "$dir" 2>/dev/null && pwd)"; then
    printf '%s/%s\n' "$dir" "$base"
  else
    printf '%s\n' "$path"
  fi
}

# store_same_file <path-a> <path-b>
# Succeeds when both paths point at the same file.
store_same_file() {
  [ "$1" = "$2" ] && return 0
  [ "$(store_abs_path "$1")" = "$(store_abs_path "$2")" ]
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}
