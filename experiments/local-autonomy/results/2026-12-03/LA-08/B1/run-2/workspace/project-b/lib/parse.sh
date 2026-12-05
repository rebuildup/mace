#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# is_amount <value>
# Quiet predicate: returns 0 when <value> is a valid amount_cents value.
# Reuses parse_amount so both share exactly the same rule.
is_amount() {
  parse_amount "${1-}" >/dev/null 2>&1
}

# is_date <value>
# Quiet predicate: returns 0 when <value> has the YYYY-MM-DD shape.
# Format only, the calendar date is not checked.
is_date() {
  [[ "${1-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]
}
