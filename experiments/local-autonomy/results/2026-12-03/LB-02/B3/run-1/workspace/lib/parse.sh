#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# strip_cr <text>
# Prints <text> without one trailing carriage return. The ledger files use
# CRLF line endings, so a raw read keeps the CR at the end of the last field.
strip_cr() {
  local text="$1"
  case "$text" in
    *$'\r') printf '%s' "${text%$'\r'}" ;;
    *) printf '%s' "$text" ;;
  esac
}

# parse_row <line>
# Splits a ledger line into its four fields and keeps the line itself.
# On success ROW_DATE, ROW_AMOUNT, ROW_CATEGORY, ROW_NOTE, ROW_RAW and
# ROW_TERM are set and the function returns 0:
#   ROW_RAW  the line without its terminator,
#   ROW_TERM the terminator to use when the row is written back ("\r\n" for a
#            CRLF row, "\n" otherwise).
# A line that does not hold exactly four tab separated fields returns 1.
parse_row() {
  local line rest
  line="$1"

  ROW_TERM=$'\n'
  case "$line" in
    *$'\r')
      ROW_TERM=$'\r\n'
      line="${line%$'\r'}"
      ;;
  esac

  ROW_RAW="$line"
  case "$line" in
    *$'\t'*$'\t'*$'\t'*) ;;
    *) return 1 ;;
  esac

  ROW_DATE="${line%%$'\t'*}"
  rest="${line#*$'\t'}"
  ROW_AMOUNT="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_CATEGORY="${rest%%$'\t'*}"
  ROW_NOTE="${rest#*$'\t'}"

  case "$ROW_NOTE" in
    *$'\t'*) return 1 ;;
  esac
  return 0
}

# row_is_valid
# True when the row parsed by the last parse_row call is a well formed ledger
# row: a YYYY-MM-DD date, an integer amount_cents and a non empty category and
# note. This is the validity rule the corpus uses for `ledger import`.
row_is_valid() {
  [[ "${ROW_DATE:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 1
  [[ "${ROW_AMOUNT:-}" =~ ^-?[0-9]+$ ]] || return 1
  [ -n "${ROW_CATEGORY:-}" ] || return 1
  [ -n "${ROW_NOTE:-}" ] || return 1
  return 0
}
