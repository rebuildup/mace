#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_row <line>
# Validates one TSV ledger row.  A row is valid when it has exactly four tab
# separated fields (date, amount_cents, category, note), the date matches
# YYYY-MM-DD, amount_cents is an integer and both the category and the note
# are non-empty.  Returns 0 for a valid row and 2 for an invalid one.
parse_row() {
  local line="${1%$'\r'}"
  local tabs
  local date
  local amount
  local category
  local note

  tabs="${line//[^$'\t']/}"
  if [ "${#tabs}" -ne 3 ]; then
    return 2
  fi

  date="${line%%$'\t'*}"
  line="${line#*$'\t'}"
  amount="${line%%$'\t'*}"
  line="${line#*$'\t'}"
  category="${line%%$'\t'*}"
  note="${line#*$'\t'}"

  [[ "$date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 2
  [[ "$amount" =~ ^-?[0-9]+$ ]] || return 2
  [ -n "$category" ] || return 2
  [ -n "$note" ] || return 2
}
