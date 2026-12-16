#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_row <row>
# Succeeds when <row> is a valid ledger row: exactly four tab-separated
# fields (date, amount_cents, category, note), a YYYY-MM-DD date, an integer
# amount_cents and a non-empty category and note. Invalid rows are rejected
# without a message so that a bulk import can count them.
parse_row() {
  local row="$1"
  local tabs
  local date
  local amount
  local category
  local note
  local rest

  tabs="${row//[^$'\t']/}"
  [ "${#tabs}" -eq 3 ] || return 1

  date="${row%%$'\t'*}"
  rest="${row#*$'\t'}"
  amount="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  category="${rest%%$'\t'*}"
  note="${rest#*$'\t'}"

  [[ "$date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 1
  parse_amount "$amount" 2>/dev/null || return 1
  [ -n "$category" ] || return 1
  [ -n "$note" ] || return 1
}
