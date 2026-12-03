#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_no_tab <name> <value>
# Rejects a value that contains a tab character: a tab would shift the TSV
# columns of the row being written. The complaint goes to stderr and the
# non-zero status is meant to abort the caller before anything is appended.
parse_no_tab() {
  local name="$1"
  local value="$2"
  if [[ "$value" == *$'\t'* ]]; then
    echo "invalid $name: must not contain a tab character" >&2
    return 2
  fi
}
