#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_field <name> <value>
# Rejects a value holding a tab. A tab would split the TSV column the value
# belongs to and corrupt the stored row.
parse_field() {
  local name="$1"
  local value="$2"
  if [[ "$value" == *$'\t'* ]]; then
    echo "$name must not contain a tab character" >&2
    return 2
  fi
}
