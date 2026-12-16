#!/usr/bin/env bash
# parse.sh — input validation helpers.

# amount_is_valid <value>
# Succeeds when <value> is an integer amount, i.e. what the ledger stores in
# its amount_cents column.
amount_is_valid() {
  [[ "${1:-}" =~ ^-?[0-9]+$ ]]
}

parse_amount() {
  if ! amount_is_valid "$1"; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# amount_to_int <value>
# Prints <value> as a plain decimal integer, so that it can be used in
# arithmetic: a leading zero would otherwise be read as an octal base.
# Prints nothing when <value> is not an integer amount.
amount_to_int() {
  local value="$1"
  local sign=""

  amount_is_valid "$value" || return 1
  case "$value" in
    -*) sign="-"; value="${value#-}" ;;
  esac
  while [ "${#value}" -gt 1 ] && [ "${value#0}" != "$value" ]; do
    value="${value#0}"
  done
  [ -n "$value" ] || value=0
  printf '%s%s\n' "$sign" "$value"
}

# parse_row <line>
# Splits a ledger row into its fields and returns them in ROW_DATE,
# ROW_AMOUNT, ROW_CATEGORY and ROW_NOTE. ROW_RAW holds the row as it was
# read, ROW_FIELDS the number of fields it carries.
#
# A ledger row has four tab separated fields; a note that contains a tab
# produces more than four, and the note keeps every tab that follows the
# third one. The fields are split on single tabs only, so an empty field
# stays empty instead of being swallowed the way a whitespace separated
# split would swallow it.
parse_row() {
  local line="$1"
  local rest
  local tabs

  # a carriage return belongs to the line ending, not to the note
  line="${line%$'\r'}"

  tabs="${line//[!$'\t']/}"

  ROW_RAW="$line"
  ROW_FIELDS=$(( ${#tabs} + 1 ))
  ROW_DATE=""
  ROW_AMOUNT=""
  ROW_CATEGORY=""
  ROW_NOTE=""

  [ "$ROW_FIELDS" -ge 4 ] || return 1

  ROW_DATE="${line%%$'\t'*}"
  rest="${line#*$'\t'}"
  ROW_AMOUNT="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_CATEGORY="${rest%%$'\t'*}"
  ROW_NOTE="${rest#*$'\t'}"
  return 0
}

# row_is_valid
# Succeeds when the row parsed by parse_row can take part in the pipeline: it
# carries the fields of a ledger row, a date, an integer amount_cents and a
# non empty category. The amount has to be readable, the checksum of an
# export is built from it.
row_is_valid() {
  [ "${ROW_FIELDS:-0}" -ge 4 ] || return 1
  [ -n "${ROW_DATE:-}" ] || return 1
  amount_is_valid "${ROW_AMOUNT:-}" || return 1
  [ -n "${ROW_CATEGORY:-}" ] || return 1
  return 0
}
