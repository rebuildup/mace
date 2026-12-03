#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_no_tab <field> <value>
# Rejects a value containing a tab character. The ledger file is tab separated,
# so a tab inside a field would push the remaining columns out of place.
parse_no_tab() {
  local field="$1"
  local value="$2"
  case "$value" in
    *$'\t'*)
      echo "$field must not contain a tab character" >&2
      return 2
      ;;
  esac
}
