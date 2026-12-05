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

# store_rows_count <file>
# Prints the number of records of <file>, 0 when the file does not exist.
store_rows_count() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf '0\n'
    return 0
  fi
  awk 'END { print NR + 0 }' "$file"
}

# store_ensure_trailing_newline <file>
# Makes sure that <file> ends with a newline, so that the next append starts
# on a new record.
store_ensure_trailing_newline() {
  local file="$1"

  [ -s "$file" ] || return 0
  if [ "$(tail -c 1 "$file" | wc -l)" -eq 0 ]; then
    printf '\n' >> "$file"
  fi
}

# store_append_rows <rows-file>
# Appends the records of <rows-file> to the ledger, byte for byte.
store_append_rows() {
  local rows="$1"
  local file
  file="$(store_path)"
  [ -s "$rows" ] || return 0
  mkdir -p "$(dirname "$file")"
  store_ensure_trailing_newline "$file"
  cat "$rows" >> "$file"
}

# store_truncate_rows <file> <keep>
# Keeps the first <keep> records of <file> and drops the rest.
store_truncate_rows() {
  local file="$1"
  local keep="$2"
  local tmp

  [ -f "$file" ] || return 0
  tmp="$(mktemp)" || return 1
  if ! awk -v n="$keep" 'NR <= n' "$file" > "$tmp"; then
    rm -f "$tmp"
    return 1
  fi
  cat "$tmp" > "$file"
  rm -f "$tmp"
}
