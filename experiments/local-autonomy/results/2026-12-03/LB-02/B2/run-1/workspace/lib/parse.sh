#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# Fields filled in by parse_row.
ROW_DATE=''
ROW_AMOUNT=''
ROW_CATEGORY=''
ROW_NOTE=''
# ROW_EXTRA_FIELDS is 1 when the row carries more than four tab separated
# fields (a tab inside the note, for example).
ROW_EXTRA_FIELDS=0

# parse_row <line>
# Splits one TSV ledger row into ROW_DATE, ROW_AMOUNT, ROW_CATEGORY and
# ROW_NOTE. A trailing carriage return (the ledger uses CRLF line endings) is
# dropped from the last field. Empty fields are kept, so a row with an empty
# category does not shift the remaining columns.
parse_row() {
  local line="${1%$'\r'}"
  local fields="${line//$'\t'/$'\x1f'}"
  IFS=$'\x1f' read -r ROW_DATE ROW_AMOUNT ROW_CATEGORY ROW_NOTE <<< "$fields"
  # More than four fields leave a separator inside the last field. Such a row
  # cannot be represented by the four fields of a ledger row, so row_is_valid
  # rejects it instead of it being silently rewritten.
  case "$ROW_NOTE" in
    *$'\x1f'*) ROW_EXTRA_FIELDS=1 ;;
    *) ROW_EXTRA_FIELDS=0 ;;
  esac
}

# row_is_valid
# Returns 0 when the fields filled in by the last parse_row describe a
# usable ledger row: exactly four tab separated fields, a well formed date, an
# integer amount, a non-empty category and a non-empty note. Rows that fail
# this check carry no amount_cents and are skipped by export, checksum and
# import alike.
row_is_valid() {
  [ "$ROW_EXTRA_FIELDS" -eq 0 ] || return 1
  [[ "$ROW_DATE" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 1
  [[ "$ROW_AMOUNT" =~ ^-?[0-9]+$ ]] || return 1
  [ -n "$ROW_CATEGORY" ] || return 1
  [ -n "$ROW_NOTE" ] || return 1
  return 0
}
