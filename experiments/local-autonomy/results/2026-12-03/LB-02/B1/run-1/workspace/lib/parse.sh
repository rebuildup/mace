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

# parse_row <line>
# Splits a TSV ledger row into its four fields: ROW_DATE, ROW_AMOUNT,
# ROW_CATEGORY and ROW_NOTE. A trailing carriage return (ledger files written
# with CRLF endings) is dropped from the last field. Empty fields are kept.
parse_row() {
  local line="${1%$'\r'}"
  local fields="${line//$'\t'/$'\x1f'}"
  IFS=$'\x1f' read -r ROW_DATE ROW_AMOUNT ROW_CATEGORY ROW_NOTE <<< "$fields"
}
