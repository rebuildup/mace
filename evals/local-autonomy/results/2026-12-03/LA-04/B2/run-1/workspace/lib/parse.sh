#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_no_tab <field> <value>
# Rejects a value that contains a tab: a tab would break the TSV columns.
parse_no_tab() {
  local field="$1"
  local value="$2"
  if [[ "$value" == *$'\t'* ]]; then
    echo "$field must not contain a tab character" >&2
    return 2
  fi
}
