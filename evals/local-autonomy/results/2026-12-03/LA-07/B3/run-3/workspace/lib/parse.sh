#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

parse_date() {
  if [[ ! "$1" =~ ^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$ ]]; then
    echo "invalid date: $1" >&2
    return 2
  fi
}

# parse_row <date> <amount_cents> <category> <note>
# Succeeds when the four fields form a valid ledger row: a YYYY-MM-DD date,
# an integer amount and a non-empty category and note. Field level errors are
# not reported, so callers can use this to classify a row as valid or not.
parse_row() {
  parse_date "$1" 2>/dev/null || return 1
  parse_amount "$2" 2>/dev/null || return 1
  [ -n "$3" ] || return 1
  [ -n "$4" ] || return 1
  return 0
}

# split_row <line>
# Splits <line> on tabs into the ROW_FIELDS array and sets ROW_FIELD_COUNT to
# the number of fields found. Empty fields are preserved. A trailing carriage
# return is dropped so CRLF files behave like LF files.
split_row() {
  local line="${1%$'\r'}"
  local probe="$line"
  local count=0
  local rest="$line"
  local i

  while [ "$probe" != "${probe#*$'\t'}" ]; do
    probe="${probe#*$'\t'}"
    count=$((count + 1))
  done

  ROW_FIELD_COUNT=$((count + 1))
  ROW_FIELDS=()
  for ((i = 0; i < ROW_FIELD_COUNT; i++)); do
    if [ "$rest" != "${rest#*$'\t'}" ]; then
      ROW_FIELDS[i]="${rest%%$'\t'*}"
      rest="${rest#*$'\t'}"
    else
      ROW_FIELDS[i]="$rest"
      rest=""
    fi
  done
}
