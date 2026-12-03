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
# Prints the five ledger statistics lines, tab separated, in this order:
#   rows       number of ledger records
#   amount     sum of amount_cents over the records that carry an integer
#   categories number of distinct categories
#   oldest     earliest YYYY-MM-DD date
#   newest     latest YYYY-MM-DD date
#
# Ledger records are tab separated: date, amount_cents, category, note.
# Blank records are ignored and a trailing CR is stripped, so a file with
# CRLF line endings reads the same as a file with LF line endings. A record
# whose amount_cents is not an integer still counts as a row but adds
# nothing to the amount total; a record whose date is not YYYY-MM-DD adds
# nothing to oldest/newest.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf 'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t\n'
    return 0
  fi

  awk -F'\t' '
    { sub(/\r$/, "") }
    NF == 0 { next }
    {
      rows++
      if ($2 ~ /^-?[0-9]+$/) { amount += $2 }
      if ($3 != "" && !($3 in cats)) { cats[$3] = 1; ncat++ }
      if ($1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) {
        if (oldest == "" || $1 < oldest) { oldest = $1 }
        if (newest == "" || $1 > newest) { newest = $1 }
      }
    }
    END {
      printf "rows\t%d\n", rows + 0
      printf "amount\t%d\n", amount + 0
      printf "categories\t%d\n", ncat + 0
      printf "oldest\t%s\n", oldest
      printf "newest\t%s\n", newest
    }
  ' "$file"
}
