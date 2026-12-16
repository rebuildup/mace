#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_row <line>
# Returns 0 when <line> is a valid ledger row: exactly four tab-separated
# fields (date, amount_cents, category, note), a YYYY-MM-DD date, an integer
# amount_cents, and a non-empty category and note. Invalid rows return 1 and
# print nothing, so an importer can skip them silently.
parse_row() {
  local line="$1"
  local rest="$line"
  local fields=()

  while :; do
    if [[ "$rest" == *$'\t'* ]]; then
      fields+=("${rest%%$'\t'*}")
      rest="${rest#*$'\t'}"
    else
      fields+=("$rest")
      break
    fi
  done

  [ "${#fields[@]}" -eq 4 ] || return 1
  [[ "${fields[0]}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 1
  parse_amount "${fields[1]}" 2>/dev/null || return 1
  [ -n "${fields[2]}" ] || return 1
  [ -n "${fields[3]}" ] || return 1
  return 0
}
