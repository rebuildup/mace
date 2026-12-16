#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_no_tabs <field> <value>
# Rejects a value that contains a tab character. A tab would be written into
# the tab-separated columns of the ledger file and corrupt the row.
parse_no_tabs() {
  local field="$1"
  local value="$2"
  case "$value" in
    *$'\t'*)
      echo "$field must not contain a tab character" >&2
      return 2
      ;;
  esac
}
