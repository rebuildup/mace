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
# Prints five "key<TAB>value" lines describing the ledger file:
#   rows       number of data lines
#   amount     sum of amount_cents
#   categories number of distinct non-empty categories
#   oldest     earliest date
#   newest     latest date
#
# A row is any non-blank line. Rows whose amount is not an integer contribute
# 0 to the sum, and rows with an empty category or a non-ISO-8601 date are
# left out of the category and date figures. Dates are compared as strings,
# which orders YYYY-MM-DD values correctly.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf 'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t\n'
    return 0
  fi

  awk -F '\t' '
    BEGIN { rows = 0; sum = 0; min = ""; max = "" }
    NF == 0 { next }
    {
      rows++
      if ($2 ~ /^-?[0-9]+$/) { sum += $2 }
      if ($3 != "") { cats[$3] = 1 }
      if ($1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) {
        if (min == "" || ($1 "") < (min "")) { min = $1 }
        if (max == "" || ($1 "") > (max "")) { max = $1 }
      }
    }
    END {
      n = 0
      for (c in cats) { n++ }
      printf "rows\t%d\n", rows
      printf "amount\t%d\n", sum
      printf "categories\t%d\n", n
      printf "oldest\t%s\n", min
      printf "newest\t%s\n", max
    }
  ' "$file"
}
