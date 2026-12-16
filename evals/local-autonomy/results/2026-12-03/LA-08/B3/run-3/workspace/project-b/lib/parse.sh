#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_row <line>
# Splits a ledger line into its four tab separated fields and validates them.
# On success the fields are published as ROW_DATE, ROW_AMOUNT, ROW_CATEGORY
# and ROW_NOTE and 0 is returned. A line that is not a ledger row returns 2.
parse_row() {
  local line="${1:-}"
  local tab=$'\t'
  local tabs fields

  tabs="${line//[^$tab]/}"
  [ "$(( ${#tabs} + 1 ))" -eq 4 ] || return 2

  fields="${line//$tab/$'\x01'}"
  IFS=$'\x01' read -r ROW_DATE ROW_AMOUNT ROW_CATEGORY ROW_NOTE <<< "$fields" || true

  [[ "$ROW_DATE" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 2
  [[ "$ROW_AMOUNT" =~ ^-?[0-9]+$ ]] || return 2
  [ -n "$ROW_CATEGORY" ] || return 2
  [ -n "$ROW_NOTE" ] || return 2
  return 0
}

# row_key
# Publishes ROW_KEY: a key that identifies the row parsed by parse_row, so
# two rows can be compared without ambiguity.
row_key() {
  ROW_KEY="${ROW_DATE}"$'\x01'"${ROW_AMOUNT}"$'\x01'"${ROW_CATEGORY}"$'\x01'"${ROW_NOTE}"
}
