#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_field <name> <value>
# Rejects values holding a tab, which would corrupt the TSV columns.
parse_field() {
  local name="$1"
  local value="$2"
  if [[ "$value" == *$'\t'* ]]; then
    echo "$name must not contain a tab" >&2
    return 2
  fi
}
