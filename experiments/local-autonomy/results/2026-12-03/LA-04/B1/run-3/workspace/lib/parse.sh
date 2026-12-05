#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_no_tab <name> <value>
# Rejects a value that contains a tab character: the ledger is TSV, so a tab
# in a field would corrupt the column layout. Returns 2 and complains on
# stderr when the value contains a tab.
parse_no_tab() {
  if [[ "$2" == *$'\t'* ]]; then
    echo "invalid $1: must not contain a tab character" >&2
    return 2
  fi
  return 0
}
