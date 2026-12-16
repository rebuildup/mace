#!/usr/bin/env bash
# store.sh — ledger file access helpers.

store_path() {
  if [ -n "${LEDGER_FILE:-}" ]; then
    printf '%s\n' "$LEDGER_FILE"
  else
    printf '%s\n' "${LEDGER_PROJECT_ROOT:?}/data/ledger.tsv"
  fi
}

# store_ensure_dir <file>
# Makes sure the directory of the ledger exists.
store_ensure_dir() {
  local file="$1"
  local dir="${file%/*}"
  if [ "$dir" = "$file" ]; then
    dir='.'
  fi
  [ -d "$dir" ] || mkdir -p "$dir"
}

# store_ensure_terminated <file>
# Makes sure the last record of the ledger ends with a line break, so a new
# row can be appended without running into it.
store_ensure_terminated() {
  local file="$1"
  [ -s "$file" ] || return 0
  # The command substitution drops the line break, so an empty result means
  # the last record ends with a line break already.
  if [ -n "$(tail -c 1 "$file")" ]; then
    printf '\n' >> "$file"
  fi
}

store_append() {
  local amount="$1"
  local category="$2"
  local note="$3"
  local file
  file="$(store_path)"
  store_ensure_dir "$file"
  store_ensure_terminated "$file"
  printf '%s\t%s\t%s\t%s\n' "$(date +%F)" "$amount" "$category" "$note" >> "$file"
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}
