#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_date <value>
# Returns 0 when the value is a YYYY-MM-DD date.
parse_date() {
  if [[ ! "$1" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then
    echo "invalid date: $1" >&2
    return 2
  fi
}

# row_is_valid <date> <amount_cents> <category> <note>
# Returns 0 when the row satisfies the import rules: the date matches
# YYYY-MM-DD, amount_cents is an integer and category and note are non-empty.
row_is_valid() {
  local date="$1"
  local amount="$2"
  local category="$3"
  local note="$4"

  parse_date "$date" 2>/dev/null || return 1
  parse_amount "$amount" 2>/dev/null || return 1
  [ -n "$category" ] || return 1
  [ -n "$note" ] || return 1
  return 0
}
