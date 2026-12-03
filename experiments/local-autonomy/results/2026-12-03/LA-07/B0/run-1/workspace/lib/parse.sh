#!/usr/bin/env bash
# parse.sh — input validation helpers.

# is_valid_amount <value>
# Returns 0 when the value is an integer (optional leading minus sign).
is_valid_amount() {
  [[ "$1" =~ ^-?[0-9]+$ ]]
}

# is_valid_date <value>
# Returns 0 when the value matches the YYYY-MM-DD date format.
is_valid_date() {
  [[ "$1" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]
}

parse_amount() {
  if ! is_valid_amount "$1"; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# validate_row <date> <amount_cents> <category> <note>
# Returns 0 when the row may be written to the ledger.
validate_row() {
  is_valid_date "$1" || return 1
  is_valid_amount "$2" || return 1
  [ -n "$3" ] || return 1
  [ -n "$4" ] || return 1
  return 0
}

# split_tsv4 <line> <var_date> <var_amount> <var_category> <var_note>
# Splits a TSV line into exactly four fields and stores them in the named
# variables. Empty fields are preserved. Returns 1 (leaving the variables
# untouched) when the line does not hold exactly three tabs.
split_tsv4() {
  local line="$1"
  local tabs="${line//[^$'\t']/}"
  if [ "${#tabs}" -ne 3 ]; then
    return 1
  fi
  local rest="$line"
  local f_date f_amount f_category f_note
  f_date="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  f_amount="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  f_category="${rest%%$'\t'*}"
  f_note="${rest#*$'\t'}"
  printf -v "$2" '%s' "$f_date"
  printf -v "$3" '%s' "$f_amount"
  printf -v "$4" '%s' "$f_category"
  printf -v "$5" '%s' "$f_note"
}
