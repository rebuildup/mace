#!/usr/bin/env bash
# calc.sh — aggregation helpers.

# sum_file <file> [category]
# Prints the sum of amount_cents. When category is non-empty, only matching
# rows are summed. Returns 1 when a category filter matches no rows.
sum_file() {
  local file="$1"
  local category="${2:-}"
  local line
  local amount
  local row_category
  local note
  local sum=0
  local matched=0

  while IFS=$'\t' read -r line amount row_category note; do
    [ -n "${amount:-}" ] || continue
    if [ -n "$category" ] && [ "$row_category" != "$category" ]; then
      continue
    fi
    sum=$((sum + amount))
    matched=1
  done < "$file"

  if [ -n "$category" ] && [ "$matched" -eq 0 ]; then
    return 1
  fi
  echo "$sum"
}

# stats_file <file>
# Prints a five line summary of the ledger file as tab separated key/value
# pairs, always in this order:
#   rows        number of ledger rows in the file
#   amount      sum of amount_cents over the rows with a numeric amount
#   categories  number of distinct non-empty categories
#   oldest      smallest date in the date column
#   newest      largest date in the date column
# Blank lines are ignored and a trailing carriage return is stripped, so a
# CRLF file parses the same as an LF file. A row that is missing a field is
# still counted as a row, it is only skipped by the aggregation that needs
# that field. A missing or empty file yields zero rows, zero amount, zero
# categories and empty dates.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf 'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t\n'
    return 0
  fi

  # The amount pattern mirrors parse_amount, the date pattern mirrors the
  # YYYY-MM-DD format of the ledger. Dates are compared as strings, which is
  # the same order as the calendar order for zero padded ISO dates.
  awk -F '\t' '
    { sub(/\r+$/, "") }
    /^[ \t]*$/ { next }
    {
      rows++
      if ($2 ~ /^-?[0-9]+$/) { amount += $2 }
      if ($3 != "") { categories[$3] = 1 }
      if ($1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) {
        if (oldest == "" || $1 < oldest) { oldest = $1 }
        if (newest == "" || $1 > newest) { newest = $1 }
      }
    }
    END {
      distinct = 0
      for (category in categories) { distinct++ }
      printf "rows\t%d\n", rows + 0
      printf "amount\t%d\n", amount + 0
      printf "categories\t%d\n", distinct
      printf "oldest\t%s\n", oldest
      printf "newest\t%s\n", newest
    }
  ' "$file"
}
