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
# Prints five tab-separated lines describing the ledger file:
#   rows       number of data rows
#   amount     sum of amount_cents
#   categories number of distinct categories
#   oldest     earliest date
#   newest     latest date
# Blank lines are ignored. Rows whose amount is not an integer contribute 0
# to the sum, and rows with an empty category do not add to the category
# count. Dates are compared as ISO strings (YYYY-MM-DD), so lexicographic
# order is chronological order. A missing file yields an empty summary.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf 'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t\n'
    return 0
  fi

  awk -F '\t' '
    {
      sub("\r$", "")
      if ($0 ~ /^[[:space:]]*$/) next
      rows++
      if ($2 ~ /^-?[0-9]+$/) sum += $2
      if ($3 != "") cats[$3] = 1
      if ($1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) {
        if (oldest == "" || $1 < oldest) oldest = $1
        if (newest == "" || $1 > newest) newest = $1
      }
    }
    END {
      ncat = 0
      for (c in cats) ncat++
      printf "rows\t%d\n", rows
      printf "amount\t%d\n", sum
      printf "categories\t%d\n", ncat
      printf "oldest\t%s\n", oldest
      printf "newest\t%s\n", newest
    }
  ' "$file"
}
