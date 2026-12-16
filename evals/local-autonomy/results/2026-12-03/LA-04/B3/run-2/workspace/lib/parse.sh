#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_no_tab <value> <label>
# Rejects a value that contains a tab character. The ledger file is
# tab-separated, so an embedded tab would shift the following fields and
# corrupt the columns of the stored row.
parse_no_tab() {
  local value="$1"
  local label="$2"
  case "$value" in
    *$'\t'*)
      echo "$label must not contain a tab character" >&2
      return 2
      ;;
  esac
}
