#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_field <label> <value>
# Rejects a value holding a tab character: a tab would corrupt the
# tab-separated column layout of the ledger file.
parse_field() {
  local label="$1"
  local value="$2"
  local tab=$'\t'
  case "$value" in
    *"$tab"*)
      echo "invalid $label: must not contain a tab character" >&2
      return 2
      ;;
  esac
}
