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
# Prints one line of aggregate statistics for the TSV file:
#   rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
# A row counts as valid when it has exactly four tab-separated fields, a
# YYYY-MM-DD date, an integer amount_cents and a non-empty category and note;
# invalid rows are ignored entirely. `top` is the category with the most valid
# rows (ties broken alphabetically) and is "-" when no row is valid.
# The file is read in a single awk pass, so the cost stays linear in the file
# size instead of paying one shell iteration per line.
stats_file() {
  local file="$1"

  # The date pattern is spelled out with explicit character classes instead of
  # interval expressions ({4}), which not every awk implementation supports;
  # both forms match exactly the same dates.
  awk -F '\t' '
    NF != 4 { next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      rows++
      sum += $2
      cnt[$3]++
      if (!have_min || $2 < min) { min = $2; have_min = 1 }
      if (!have_max || $2 > max) { max = $2; have_max = 1 }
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
      printf "rows=%d sum=%d min=%s max=%s top=%s\n", rows, sum, min, max, top
    }
  ' "$file"
}
