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
# Prints one summary line for the ledger TSV file:
#   rows=<n> sum=<n> min=<n> max=<n> top=<category>
# A row counts when it is valid for "ledger import": exactly four tab
# separated fields, a YYYY-MM-DD date, an integer amount_cents and a
# non-empty category and note. Invalid rows are ignored entirely.
# The scan is a single awk pass, so large files stay fast.
stats_file() {
  local file="$1"

  awk -F'\t' '
    NF != 4 { next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      rows++
      sum += $2
      cnt[$3]++
      if (min == "" || $2 < min) min = $2
      if ($2 > max) max = $2
    }
    END {
      top = "-"
      best = -1
      for (c in cnt) {
        if (cnt[c] > best || (cnt[c] == best && c < top)) {
          best = cnt[c]
          top = c
        }
      }
      if (rows == 0) {
        min = 0
        max = 0
      }
      printf "rows=%d sum=%d min=%d max=%d top=%s\n", rows, sum, min, max, top
    }
  ' "$file"
}
