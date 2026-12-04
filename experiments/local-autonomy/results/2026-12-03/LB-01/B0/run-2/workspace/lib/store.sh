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
  # A ledger whose last row has no line break (the importer leaves it that
  # way) needs the line break before the new row, otherwise the row would be
  # appended to the row that is stored already.
  if [ -s "$file" ] && [ -n "$(tail -c 1 "$file")" ]; then
    printf '\n' >> "$file"
  fi
  printf '%s\t%s\t%s\t%s\n' "$(date +%F)" "$amount" "$category" "$note" >> "$file"
}

# store_append_block <block>
#   Stores the rows of <block> in the ledger.  The rows are separated by a
#   line break and the last row that is stored stays unterminated.
store_append_block() {
  local block="$1"
  local file
  local sep=""
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  if [ -s "$file" ] && [ -n "$(tail -c 1 "$file")" ]; then
    sep=$'\n'
  fi
  LC_ALL=C awk -v sep="$sep" '
    {
      if (printed) printf "\n"
      else printf "%s", sep
      printf "%s", $0
      printed = 1
    }
  ' "$block" >> "$file"
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}
