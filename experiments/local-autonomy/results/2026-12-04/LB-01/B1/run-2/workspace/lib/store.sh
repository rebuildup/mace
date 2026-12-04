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

# store_row_count <file> — number of records in <file>, 0 when the file is
# missing. A last record without a trailing newline still counts.
store_row_count() {
  local file="$1"
  if [ ! -f "$file" ]; then
    printf '0\n'
    return 0
  fi
  LC_ALL=C awk 'END { print NR + 0 }' "$file"
}

# store_truncate_rows <file> <rows> — keep only the first <rows> records of
# <file>, byte for byte. Used to roll a half stored import back.
store_truncate_rows() {
  local file="$1" rows="$2"
  [ -f "$file" ] || return 0
  local total tmp
  total="$(store_row_count "$file")"
  [ "$total" -gt "$rows" ] || return 0
  tmp="$file.truncate.$$"
  head -n "$rows" "$file" > "$tmp"
  mv -f "$tmp" "$file"
}

# store_append_rows <file> <rows_file> — append the rows of <rows_file> to
# <file> byte for byte. A line break is inserted first when <file> does not
# end with one, so the appended rows always start on their own line.
store_append_rows() {
  local file="$1" rows_file="$2"
  [ -f "$rows_file" ] || return 0
  mkdir -p "$(dirname "$file")"
  if [ -s "$file" ]; then
    local last
    last="$(tail -c 1 "$file")"
    if [ -n "$last" ]; then
      printf '\n' >> "$file"
    fi
  fi
  cat "$rows_file" >> "$file"
}
