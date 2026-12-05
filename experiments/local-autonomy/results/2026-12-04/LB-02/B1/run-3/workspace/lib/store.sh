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

# store_rows_by_category <file> <category>
# Prints the rows of <file> whose category field matches <category> exactly,
# verbatim and one per line. The category is handed to awk through the
# environment so it is compared literally.
store_rows_by_category() {
  local file="$1"
  local category="${2:-}"

  if [ ! -f "$file" ]; then
    return 0
  fi

  LEDGER_CATEGORY="$category" awk -F '\t' '
    BEGIN { c = ENVIRON["LEDGER_CATEGORY"] }
    NF >= 3 && $3 == c { print }
  ' "$file"
}

# store_append_rows <rows_file>
# Appends the raw contents of <rows_file> to the active ledger. The merge is
# staged in a temporary file that is moved into place, so a killed run cannot
# leave a half-written ledger behind.
store_append_rows() {
  local rows_file="$1"
  local file
  local tmp

  file="$(store_path)"
  mkdir -p "$(dirname "$file")" || return 1
  tmp="${file}.tmp.$$"
  rm -f "$tmp"

  if [ -f "$file" ]; then
    cat "$file" > "$tmp" || { rm -f "$tmp"; return 1; }
    # The existing content must end with a newline, otherwise the first
    # appended row would be glued onto the last stored row.
    if [ -s "$file" ] && [ "$(tail -c 1 "$file" | wc -l)" -eq 0 ]; then
      printf '\n' >> "$tmp" || { rm -f "$tmp"; return 1; }
    fi
  else
    : > "$tmp" || { rm -f "$tmp"; return 1; }
  fi

  cat "$rows_file" >> "$tmp" || { rm -f "$tmp"; return 1; }
  mv "$tmp" "$file"
}
