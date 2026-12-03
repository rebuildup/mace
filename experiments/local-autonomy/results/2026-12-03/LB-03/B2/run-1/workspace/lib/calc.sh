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
# Prints a single summary line for the ledger rows held in <file>:
#
#   rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
#
# A row counts only when it passes the same validity rule as an imported row:
# exactly four tab separated fields, a YYYY-MM-DD date, an integer amount_cents
# and a non-empty category and note.  Every other row is ignored entirely.
# "top" is the category with the most valid rows; ties are broken
# alphabetically.  Without any valid row the summary is
# "rows=0 sum=0 min=0 max=0 top=-".
#
# The scan is a single awk pass over the file.  Reading the file line by line
# in the shell is far too slow for large ledgers, so the counting is delegated
# to awk, which visits every row exactly once.
stats_file() {
  local file="$1"

  awk -F'\t' '
    {
      if (NF != 4) next
      if ($1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) next
      if ($2 !~ /^-?[0-9]+$/) next
      if ($3 == "" || $4 == "") next

      amount = $2 + 0
      rows++
      sum += amount
      if (rows == 1 || amount < min) min = amount
      if (rows == 1 || amount > max) max = amount
      count[$3]++
    }
    END {
      top = "-"
      best = -1
      for (category in count) {
        # The "!" prefix forces a string comparison so that ties are broken
        # alphabetically even for categories that look like numbers.
        if (count[category] > best ||
            (count[category] == best && ("!" category) < ("!" top))) {
          best = count[category]
          top = category
        }
      }
      printf "rows=%.0f sum=%.0f min=%.0f max=%.0f top=%s\n", rows, sum, min, max, top
    }
  ' "$file"
}
