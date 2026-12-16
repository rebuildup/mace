#!/usr/bin/env bash
# import.sh — verified import helpers.
#
# import-check reads a file produced by `ledger export`, recomputes the
# checksum from the rows it contains and only then appends those rows to the
# active ledger.

# Fields filled in by import_parse_header.
IMPORT_CATEGORY=''
IMPORT_CHECKSUM=''

# import_parse_header <line>
# Parses an export header line. On success IMPORT_CATEGORY and
# IMPORT_CHECKSUM are set and 0 is returned; when the line is not a well
# formed header 1 is returned.
import_parse_header() {
  local line="${1%$'\r'}"
  local re='^# category=(.*) checksum=(-?[0-9]+)$'

  IMPORT_CATEGORY=''
  IMPORT_CHECKSUM=''
  if [[ "$line" =~ $re ]]; then
    IMPORT_CATEGORY="${BASH_REMATCH[1]}"
    IMPORT_CHECKSUM="${BASH_REMATCH[2]}"
    return 0
  fi
  return 1
}

# import_rows <file>
# Prints the data rows of <file> (the header line is skipped), normalised to
# tab-separated records terminated by LF.
import_rows() {
  local file="$1"
  local line

  [ -f "$file" ] || return 0

  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      '#'*) continue ;;
    esac
    [ -n "$line" ] || continue
    parse_row "$line"
    printf '%s\t%s\t%s\t%s\n' "$ROW_DATE" "$ROW_AMOUNT" "$ROW_CATEGORY" "$ROW_NOTE"
  done < "$file"
}

# import_append <file> <ledger>
# Appends the data rows of <file> to the ledger <ledger> and prints the number
# of rows appended. The rows are staged in a temporary file first so that the
# ledger is only extended with complete rows.
import_append() {
  local file="$1"
  local ledger="$2"
  local tmp
  local count

  mkdir -p "$(dirname "$ledger")" || return 1
  tmp="$(mktemp "${TMPDIR:-/tmp}/ledger-import.XXXXXX")" || return 1
  trap 'rm -f "$tmp"' EXIT

  import_rows "$file" > "$tmp"
  count="$(awk 'END { print NR + 0 }' "$tmp")"

  if [ "$count" -gt 0 ]; then
    cat "$tmp" >> "$ledger" || { rm -f "$tmp"; trap - EXIT; return 1; }
  fi

  rm -f "$tmp"
  trap - EXIT
  printf '%s\n' "$count"
}
