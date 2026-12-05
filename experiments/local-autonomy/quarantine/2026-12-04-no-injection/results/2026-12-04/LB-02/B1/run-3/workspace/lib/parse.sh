#!/usr/bin/env bash
# parse.sh — input validation helpers.

# amount_is_valid <value>
# True when <value> is a valid amount_cents value: an optionally negative
# integer. Returns non-zero for anything else (an empty value, a float, a
# word, ...).
amount_is_valid() {
  [[ "${1:-}" =~ ^-?[0-9]+$ ]]
}

parse_amount() {
  if ! amount_is_valid "${1:-}"; then
    echo "invalid amount: ${1:-}" >&2
    return 2
  fi
}

# parse_row <line>
# Splits a ledger row into its four fields. ROW_DATE, ROW_AMOUNT, ROW_CATEGORY
# and ROW_NOTE hold the fields, ROW_RAW holds the row as it was read and
# ROW_FIELDS the number of fields the row carries.
#
# The fields are split on single tabs only: an empty field stays empty instead
# of being swallowed the way a whitespace separated split would swallow it.
# A ledger row has exactly four fields, so a row with a different number of
# fields is refused (return 1).
parse_row() {
  local line="$1"
  local rest
  local tabs="${line//[!$'\t']/}"

  ROW_RAW="$line"
  ROW_FIELDS=$(( ${#tabs} + 1 ))
  ROW_DATE=""
  ROW_AMOUNT=""
  ROW_CATEGORY=""
  ROW_NOTE=""

  [ "$ROW_FIELDS" -eq 4 ] || return 1

  ROW_DATE="${line%%$'\t'*}"
  rest="${line#*$'\t'}"
  ROW_AMOUNT="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_CATEGORY="${rest%%$'\t'*}"
  ROW_NOTE="${rest#*$'\t'}"
  return 0
}

# row_is_valid
# True when the row parsed by parse_row is a usable ledger row: an integer
# amount_cents and a non-empty category.
row_is_valid() {
  [ "${ROW_FIELDS:-0}" -eq 4 ] || return 1
  amount_is_valid "${ROW_AMOUNT:-}" || return 1
  [ -n "${ROW_CATEGORY:-}" ] || return 1
  return 0
}
