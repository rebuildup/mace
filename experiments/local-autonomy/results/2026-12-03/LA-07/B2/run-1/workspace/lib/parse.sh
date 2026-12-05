#!/usr/bin/env bash
# parse.sh — input validation helpers.
#
# The accepted shapes of the ledger fields live here, so that the command
# line parser and the import command agree on them.

# amount_cents: an optional minus sign followed by digits.
AMOUNT_RE='^-?[0-9]+$'

# date: YYYY-MM-DD.
DATE_RE='^[0-9]{4}-[0-9]{2}-[0-9]{2}$'

parse_amount() {
  if [[ ! "$1" =~ $AMOUNT_RE ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}
