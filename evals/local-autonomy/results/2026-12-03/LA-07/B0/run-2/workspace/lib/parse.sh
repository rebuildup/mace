#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# is_amount <value> — true when <value> is an integer amount in cents.
is_amount() {
  [[ "$1" =~ ^-?[0-9]+$ ]]
}

# is_date <value> — true when <value> matches YYYY-MM-DD.
is_date() {
  [[ "$1" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]
}
