#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_text <name> <value>
# Rejects a value that contains a tab character: a tab would split the value
# across TSV columns and corrupt the ledger file.
parse_text() {
  local name="$1"
  local value="$2"
  if [[ "$value" == *$'\t'* ]]; then
    echo "$name must not contain a tab character" >&2
    return 2
  fi
}
