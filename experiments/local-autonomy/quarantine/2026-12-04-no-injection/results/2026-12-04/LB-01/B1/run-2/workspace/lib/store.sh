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
  # A ledger whose last record has no line break would swallow the new row.
  if [ "$(store_terminated "$file")" = "0" ]; then
    printf '\n' >> "$file"
  fi
  printf '%s\t%s\t%s\t%s\n' "$(date +%F)" "$amount" "$category" "$note" >> "$file"
}

# store_terminated <file>
#   Prints 1 when the last record of <file> ends with a line break and 0 when
#   it does not.  An empty file counts as terminated.
store_terminated() {
  local file="$1"
  if [ -s "$file" ] && [ -n "$(tail -c 1 -- "$file")" ]; then
    printf '0\n'
  else
    printf '1\n'
  fi
}

# store_append_records <file> <block> <skip>
#   Appends the records of <block> from the record <skip> on to <file>.  The
#   records are separated by a line break, the last record of <file> is not
#   terminated by one.
store_append_records() {
  local file="$1"
  local block="$2"
  local skip="$3"
  local sep=""
  mkdir -p "$(dirname "$file")"
  [ -f "$file" ] || : > "$file"
  # The ledger may end without a line break; the new records then start on a
  # line of their own.
  if [ "$(store_terminated "$file")" = "0" ]; then
    sep=$'\n'
  fi
  LC_ALL=C awk -v skip="$skip" -v sep="$sep" '
    NR > skip {
      if (printed) printf "\n"
      else printf "%s", sep
      printf "%s", $0
      printed = 1
    }
  ' "$block" >> "$file"
}

# store_drop_tail <file> <bytes>
#   Removes the last <bytes> bytes of the ledger, that is a record that was cut
#   in half by an interrupted append.
store_drop_tail() {
  local file="$1"
  local bytes="$2"
  local size
  local keep
  local tmp
  size="$(LC_ALL=C wc -c < "$file" | tr -d '[:space:]')"
  keep=$((size - bytes))
  [ "$keep" -ge 0 ] || return 0
  tmp="$(mktemp "${file}.import-tmp.XXXXXX")" || return 1
  LC_ALL=C head -c "$keep" "$file" > "$tmp"
  mv -f "$tmp" "$file"
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}
