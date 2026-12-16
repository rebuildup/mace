#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# Row validity rule, shared by `ledger import` and `ledger stats`.
#
# A row is valid when it has exactly four tab-separated fields, a YYYY-MM-DD
# date, an integer amount_cents and a non-empty category and note. Rows that
# fail the rule are ignored entirely.
#
# It is kept as an awk program fragment (not a shell function) so that a whole
# file can be filtered in a single awk pass instead of one shell iteration per
# line. Splice it into an awk program with -F'\t':
#
#   awk -F'\t' "$LEDGER_VALID_ROW_AWK"' { ... }' file
#
# The character classes are spelled out instead of using {n} interval
# expressions so the rule also works on awks without interval support.
LEDGER_VALID_ROW_AWK='
NF != 4 { next }
$1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { next }
$2 !~ /^-?[0-9]+$/ { next }
$3 == "" || $4 == "" { next }
'
