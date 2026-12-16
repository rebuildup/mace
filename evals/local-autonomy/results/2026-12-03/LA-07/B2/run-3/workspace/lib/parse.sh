#!/usr/bin/env bash
# parse.sh — input validation helpers.

# Accepted shapes of the ledger fields. They are unanchored regular
# expressions; anchor them with ^ and $ where a whole value has to match.
# DATE_RE and AMOUNT_RE are shared by the command line parser and the TSV
# importer, so both agree on what a valid date and a valid amount look like.
#
# The character classes spell out the repetition instead of using {n}
# intervals, which not every awk implementation supports.
DATE_RE='[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
AMOUNT_RE='-?[0-9]+'

# The ledger format separates its four columns with a literal tab.
TAB=$'\t'

# One valid ledger row: four tab separated fields (date, amount_cents,
# category, note). The date matches YYYY-MM-DD, the amount is an integer
# and the category and the note are not empty. The field patterns exclude
# the tab itself, so a row with a missing, an empty or an extra field
# never matches.
ROW_RE="^${DATE_RE}${TAB}${AMOUNT_RE}${TAB}[^${TAB}]+${TAB}[^${TAB}]+$"

parse_amount() {
  if [[ ! "$1" =~ ^${AMOUNT_RE}$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}
