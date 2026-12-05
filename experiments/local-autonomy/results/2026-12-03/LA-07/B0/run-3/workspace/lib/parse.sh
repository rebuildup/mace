#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# valid_date <value>
# Returns 0 when <value> matches YYYY-MM-DD.
valid_date() {
  [[ "$1" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]
}

# valid_row <date> <amount> <category> <note>
# Returns 0 when the four fields form a valid ledger row.
valid_row() {
  valid_date "$1" || return 1
  parse_amount "$2" >/dev/null 2>&1 || return 1
  [ -n "$3" ] || return 1
  [ -n "$4" ] || return 1
  return 0
}
