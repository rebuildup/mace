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
# Prints one summary line for <file>:
#   rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
# A row counts as valid when it has exactly four tab-separated fields, a
# YYYY-MM-DD date, an integer amount_cents and a non-empty category and note;
# invalid rows are ignored entirely. top is the category with the most valid
# rows, ties broken alphabetically ("-" when there is no valid row).
# The file is scanned in a single awk pass, so it stays fast on large files.
stats_file() {
  local file="$1"
  awk -F'\t' '
    BEGIN { rows = 0; sum = 0; min = 0; max = 0; seen = 0 }
    NF != 4 { next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      rows++
      sum += $2
      cnt[$3]++
      if (!seen) { min = $2; max = $2; seen = 1 }
      else {
        if ($2 < min) min = $2
        if ($2 > max) max = $2
      }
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
      if (rows == 0) { min = 0; max = 0 }
      print "rows=" rows, "sum=" sum, "min=" min, "max=" max, "top=" top
    }
  ' "$file"
}
