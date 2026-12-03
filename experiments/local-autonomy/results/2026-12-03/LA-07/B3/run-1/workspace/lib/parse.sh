#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# date_is_valid <value>
# Returns 0 when the value looks like a YYYY-MM-DD date.
date_is_valid() {
  [[ "$1" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]
}

# amount_is_valid <value>
# Returns 0 when the value is an integer amount. Uses the same rule as
# parse_amount, but stays quiet so bulk imports can skip bad rows.
amount_is_valid() {
  [[ "$1" =~ ^-?[0-9]+$ ]]
}

# value_is_filled <value>
# Returns 0 when the value holds something other than whitespace.
value_is_filled() {
  local value="$1"
  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"
  [ -n "$value" ]
}

# split_tsv <line>
# Splits <line> on tab characters into the TSV_FIELDS array. Empty fields are
# kept, so a four column row keeps its shape and an empty column stays empty.
split_tsv() {
  local rest="$1"
  TSV_FIELDS=()
  while :; do
    if [ "${rest#*$'\t'}" != "$rest" ]; then
      TSV_FIELDS+=("${rest%%$'\t'*}")
      rest="${rest#*$'\t'}"
    else
      TSV_FIELDS+=("$rest")
      break
    fi
  done
}
