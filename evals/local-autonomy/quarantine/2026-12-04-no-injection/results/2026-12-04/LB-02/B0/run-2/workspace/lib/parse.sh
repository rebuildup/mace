#!/usr/bin/env bash
# parse.sh — input validation helpers.

# amount_is_valid <value>
# Returns 0 when <value> is a valid integer amount, non-zero otherwise.
amount_is_valid() {
  [[ "$1" =~ ^-?[0-9]+$ ]]
}

parse_amount() {
  if ! amount_is_valid "$1"; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}
