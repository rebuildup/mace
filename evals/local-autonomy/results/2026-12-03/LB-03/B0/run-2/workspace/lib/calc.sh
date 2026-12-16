#!/usr/bin/env bash
# calc.sh — aggregation helpers.

# stats_file <file>
# Prints a single summary line for a TSV ledger file:
#   rows=<valid rows> sum=<total cents> min=<min cents> max=<max cents> top=<category>
# Only rows that pass the import validity rule are counted: exactly four
# tab-separated fields, a YYYY-MM-DD date, an integer amount_cents, and a
# non-empty category and note. Invalid rows are ignored entirely.
# top is the category with the most valid rows; ties break alphabetically.
# The whole file is read in one awk pass because a per-line shell loop is far
# too slow on large files.
stats_file() {
  local file="$1"

  awk -F'\t' '
    NF != 4 { next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      amount = $2 + 0
      rows++
      sum += amount
      counts[$3]++
      if (rows == 1 || amount < min) { min = amount }
      if (rows == 1 || amount > max) { max = amount }
    }
    END {
      top = "-"
      best = 0
      for (c in counts) {
        if (counts[c] > best || (counts[c] == best && c < top)) {
          best = counts[c]
          top = c
        }
      }
      if (rows == 0) { min = 0; max = 0 }
      printf "rows=%.0f sum=%.0f min=%.0f max=%.0f top=%s\n", rows, sum, min, max, top
    }
  ' "$file"
}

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
