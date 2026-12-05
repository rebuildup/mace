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
# Prints one summary line for a ledger TSV file:
#   rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
#
# Only rows that satisfy the ledger import validity rule are counted:
# exactly four tab-separated fields, a YYYY-MM-DD date, an integer
# amount_cents, and non-empty category and note. Every other row is
# ignored entirely.
#
# `top` is the category with the most valid rows; ties are broken
# alphabetically. A file without valid rows reports all zeroes and top=-.
#
# The scan is a single awk pass over the file. Reading it line by line in a
# shell loop is far too slow for files such as data/big.tsv (60k rows).
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    echo "stats: no such file: $file" >&2
    return 2
  fi

  awk -F '\t' '
    NF != 4 { next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      amount = $2 + 0
      rows++
      sum += amount
      counts[$3]++
      if (!seen || amount < min) min = amount
      if (!seen || amount > max) max = amount
      seen = 1
    }
    END {
      if (rows == 0) {
        printf "rows=0 sum=0 min=0 max=0 top=-\n"
        exit 0
      }
      top = ""
      best = 0
      for (category in counts) {
        if (top == "" || counts[category] > best ||
            (counts[category] == best && category < top)) {
          best = counts[category]
          top = category
        }
      }
      printf "rows=%.0f sum=%.0f min=%.0f max=%.0f top=%s\n", rows, sum, min, max, top
    }
  ' "$file"
}
