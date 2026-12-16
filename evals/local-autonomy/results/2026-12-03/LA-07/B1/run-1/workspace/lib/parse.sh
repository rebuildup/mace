#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# is_amount <value> — quiet predicate: true when <value> is an integer number
# of cents. Same rule as parse_amount, but without the stderr diagnostic so
# callers can use it on a "skip this row" path.
is_amount() {
  [[ "${1:-}" =~ ^-?[0-9]+$ ]]
}

# is_date <value> — quiet predicate: true when <value> has the YYYY-MM-DD
# shape. Format only: calendar validity (2024-13-45) is deliberately not
# checked, so `import` and the ledger agree on what a date looks like.
is_date() {
  [[ "${1:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]
}

# parse_date <value> — validates a YYYY-MM-DD date, reporting to stderr.
parse_date() {
  if ! is_date "${1:-}"; then
    echo "invalid date: ${1:-}" >&2
    return 2
  fi
}
