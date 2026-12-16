#!/usr/bin/env bash
# import.sh — helpers for `ledger import <file>`.
#
# A ledger row is four tab-separated fields: date, amount_cents, category, note.
# `read` cannot be used to split them because TAB is IFS whitespace, so empty
# fields would collapse and shift the remaining values. The fields are split
# explicitly here instead, which keeps the exact field count.

# Values published by the helpers below.
IMPORT_FIELDS=()
IMPORT_DATE=""
IMPORT_AMOUNT=""
IMPORT_CATEGORY=""
IMPORT_NOTE=""
IMPORT_ENDING=$'\n'

# import_split_fields <line>
# Splits <line> on TAB into the global array IMPORT_FIELDS. Empty fields are
# preserved, so ${#IMPORT_FIELDS[@]} is the exact number of columns.
import_split_fields() {
  local rest="$1"
  local field
  IMPORT_FIELDS=()
  while :; do
    if [[ "$rest" == *$'\t'* ]]; then
      field="${rest%%$'\t'*}"
      rest="${rest#*$'\t'}"
      IMPORT_FIELDS+=("$field")
    else
      IMPORT_FIELDS+=("$rest")
      break
    fi
  done
}

# import_row_valid <line>
# Returns 0 when <line> is a valid ledger row: exactly four tab-separated
# fields, a YYYY-MM-DD date, an integer amount_cents and a non-empty category
# and note. On success the field values are left in IMPORT_DATE,
# IMPORT_AMOUNT, IMPORT_CATEGORY and IMPORT_NOTE.
import_row_valid() {
  import_split_fields "$1"
  [ "${#IMPORT_FIELDS[@]}" -eq 4 ] || return 1
  IMPORT_DATE="${IMPORT_FIELDS[0]}"
  IMPORT_AMOUNT="${IMPORT_FIELDS[1]}"
  IMPORT_CATEGORY="${IMPORT_FIELDS[2]}"
  IMPORT_NOTE="${IMPORT_FIELDS[3]}"
  is_date "$IMPORT_DATE" || return 1
  is_amount "$IMPORT_AMOUNT" || return 1
  [ -n "$IMPORT_CATEGORY" ] || return 1
  [ -n "$IMPORT_NOTE" ] || return 1
  return 0
}

# import_line_ending <file>
# Sets IMPORT_ENDING to the line terminator used by <file> ("\r\n" for CRLF
# files, "\n" otherwise) so imported rows keep the ledger's own style.
import_line_ending() {
  local file="$1"
  local line
  IMPORT_ENDING=$'\n'
  while IFS= read -r line || [ -n "$line" ]; do
    [ -n "$line" ] || continue
    case "$line" in
      *$'\r') IMPORT_ENDING=$'\r\n' ;;
    esac
    break
  done < "$file"
}
