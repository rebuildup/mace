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
# Prints one line: rows=<n> sum=<cents> min=<min> max=<max> top=<category>
# over the valid rows of a four-column TSV file (date, amount_cents, category,
# note). A row is valid when it has exactly four tab-separated fields, the date
# matches YYYY-MM-DD, the amount is an integer, and both category and note are
# non-empty. Invalid rows are ignored entirely.
# One awk pass: a per-line shell loop is far too slow for 60k rows.
stats_file() {
  local file="$1"

  awk -F '\t' '
    NF != 4 { next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      rows++
      sum += $2
      cnt[$3]++
      # Seed min/max from the first valid row, not from 0, so that an
      # all-negative file still reports its real maximum.
      if (rows == 1) { min = $2; max = $2 }
      else {
        if ($2 + 0 < min + 0) min = $2
        if ($2 + 0 > max + 0) max = $2
      }
    }
    END {
      top = "-"; best = -1
      for (c in cnt) {
        if (cnt[c] > best || (cnt[c] == best && c < top)) { best = cnt[c]; top = c }
      }
      if (rows == 0) {
        printf "rows=0 sum=0 min=0 max=0 top=-\n"
        exit
      }
      printf "rows=%d sum=%.0f min=%s max=%s top=%s\n", rows, sum, min, max, top
    }
  ' "$file"
}
