#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_date <value>
# Returns 0 when <value> is a real calendar date in YYYY-MM-DD form.
parse_date() {
  local value="$1"
  if [[ ! "$value" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then
    echo "invalid date: $value" >&2
    return 2
  fi
  local year=$((10#${value:0:4}))
  local month=$((10#${value:5:2}))
  local day=$((10#${value:8:2}))
  local max_day
  case "$month" in
    1|3|5|7|8|10|12) max_day=31 ;;
    4|6|9|11) max_day=30 ;;
    2)
      if { [ $((year % 4)) -eq 0 ] && [ $((year % 100)) -ne 0 ]; } || [ $((year % 400)) -eq 0 ]; then
        max_day=29
      else
        max_day=28
      fi
      ;;
    *)
      echo "invalid date: $value" >&2
      return 2
      ;;
  esac
  if [ "$day" -lt 1 ] || [ "$day" -gt "$max_day" ]; then
    echo "invalid date: $value" >&2
    return 2
  fi
}

# split_row <line>
# Splits a tab-separated row into exactly four fields and stores them in
# ROW_DATE, ROW_AMOUNT, ROW_CATEGORY and ROW_NOTE. Returns 2 when the row
# does not have exactly four tab-separated fields.
split_row() {
  local line="$1"
  local tabs="${line//[!$'\t']/}"
  if [ "${#tabs}" -ne 3 ]; then
    return 2
  fi
  local rest
  ROW_DATE="${line%%$'\t'*}"
  rest="${line#*$'\t'}"
  ROW_AMOUNT="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_CATEGORY="${rest%%$'\t'*}"
  ROW_NOTE="${rest#*$'\t'}"
}

# validate_row <line>
# Returns 0 when <line> is a valid ledger row: exactly four tab-separated
# fields, a YYYY-MM-DD date, an integer amount_cents and a non-empty
# category and note. On success the fields are left in ROW_*.
validate_row() {
  local line="$1"
  split_row "$line" || return 2
  parse_date "$ROW_DATE" || return 2
  parse_amount "$ROW_AMOUNT" || return 2
  local category="${ROW_CATEGORY%$'\r'}"
  local note="${ROW_NOTE%$'\r'}"
  [ -n "$category" ] || return 2
  [ -n "$note" ] || return 2
}
