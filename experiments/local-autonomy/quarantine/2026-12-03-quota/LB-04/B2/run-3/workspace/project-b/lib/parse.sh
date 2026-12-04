#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# rows_valid <file>
# Writes the valid ledger rows of <file> to stdout, one row per line. A row
# is valid when it has exactly four tab-separated fields, a YYYY-MM-DD date,
# an integer amount_cents and a non-empty category and note; invalid rows are
# dropped. One trailing carriage return is ignored, so rows exported from a
# CRLF file are accepted. Returns 1 when <file> cannot be read.
rows_valid() {
  local file="$1"

  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    return 1
  fi

  awk -F'\t' '
    NF == 4 {
      d = $1; a = $2; c = $3; n = $4
      sub(/\r$/, "", d); sub(/\r$/, "", a); sub(/\r$/, "", c); sub(/\r$/, "", n)
      if (d ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ && a ~ /^-?[0-9]+$/ && c != "" && n != "") {
        printf "%s\t%s\t%s\t%s\n", d, a, c, n
      }
    }
  ' "$file"
}
