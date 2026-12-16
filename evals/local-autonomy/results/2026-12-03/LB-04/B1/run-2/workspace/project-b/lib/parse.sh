#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_import_file <src> <outfile>
# Splits <src> into valid and invalid ledger rows. Every valid row is
# written to <outfile>, one row per line and LF terminated, with a single
# trailing CR removed. Invalid rows are dropped. Prints the number of
# valid rows and the number of invalid rows, separated by a space.
#
# A valid row has exactly four tab-separated fields (date, amount_cents,
# category, note), a YYYY-MM-DD date, an integer amount_cents and a
# non-empty category and note.
parse_import_file() {
  LEDGER_IMPORT_OUT="$2" awk -F '\t' '
    BEGIN { out = ENVIRON["LEDGER_IMPORT_OUT"] }
    { sub(/\r$/, "") }
    NF == 4 &&
      $1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ &&
      $2 ~ /^-?[0-9]+$/ &&
      $3 != "" && $4 != "" { print > out; imported++; next }
    { skipped++ }
    END { printf "%d %d\n", imported + 0, skipped + 0 }
  ' "$1"
}
