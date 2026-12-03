#!/usr/bin/env bash
# parse.sh — input validation helpers.

# is_valid_amount <value>
# Returns 0 when <value> is an integer amount (optional leading minus sign).
is_valid_amount() {
  [[ "${1-}" =~ ^-?[0-9]+$ ]]
}

# is_valid_date <value>
# Returns 0 when <value> matches the YYYY-MM-DD date format.
is_valid_date() {
  [[ "${1-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]
}

# parse_amount <value>
# Fails when <value> is not a valid amount.
parse_amount() {
  if ! is_valid_amount "$1"; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# is_valid_row <date> <amount_cents> <category> <note>
# Returns 0 when the four fields form a valid ledger row.
is_valid_row() {
  is_valid_date "$1" || return 1
  is_valid_amount "$2" || return 1
  [ -n "${3-}" ] || return 1
  [ -n "${4-}" ] || return 1
  return 0
}

# split_tabs <line>
# Splits <line> on tab characters into the array `tsv_fields` of the calling
# scope. Empty fields are preserved, including a trailing empty field.
split_tabs() {
  local rest="${1-}"
  tsv_fields=()
  while :; do
    if [[ "$rest" == *$'\t'* ]]; then
      tsv_fields+=("${rest%%$'\t'*}")
      rest="${rest#*$'\t'}"
    else
      tsv_fields+=("$rest")
      break
    fi
  done
}
