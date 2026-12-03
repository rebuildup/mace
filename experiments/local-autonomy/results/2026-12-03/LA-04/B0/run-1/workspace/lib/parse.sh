#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# reject_tab <value> <field> — fail when <value> holds a tab character.
# The ledger is tab separated, so a tab inside a field would split it into
# extra columns and corrupt the row.
reject_tab() {
  local value="$1"
  local field="$2"
  if [[ "$value" == *$'\t'* ]]; then
    echo "$field must not contain a tab character" >&2
    return 2
  fi
}
