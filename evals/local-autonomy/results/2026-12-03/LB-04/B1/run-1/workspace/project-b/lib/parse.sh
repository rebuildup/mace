#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# row_valid <line>
# Returns 0 when <line> is a valid ledger row:
#   - exactly four tab-separated fields
#   - field 1 is a YYYY-MM-DD date (format only, no calendar validation)
#   - field 2 is an integer amount_cents (an optional leading '-' is allowed)
#   - field 3 (category) and field 4 (note) are non-empty
# A single trailing CR (CRLF line ending) is not part of the note.
row_valid() {
  local line="$1"
  local tabs=0
  local scan="$line"
  local row_date row_amount row_category row_note rest

  # Count the fields explicitly: a fifth column must not be folded into the
  # note, and an empty trailing field still counts as a field.
  while [ "$scan" != "${scan#*$'\t'}" ]; do
    scan="${scan#*$'\t'}"
    tabs=$((tabs + 1))
  done
  [ "$tabs" -eq 3 ] || return 1

  row_date="${line%%$'\t'*}"
  rest="${line#*$'\t'}"
  row_amount="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  row_category="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  row_note="$rest"
  row_note="${row_note%$'\r'}"

  [[ "$row_date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 1
  [[ "$row_amount" =~ ^-?[0-9]+$ ]] || return 1
  [ -n "$row_category" ] || return 1
  [ -n "$row_note" ] || return 1
}
