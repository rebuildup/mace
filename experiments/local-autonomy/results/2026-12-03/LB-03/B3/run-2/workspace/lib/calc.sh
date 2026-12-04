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
# Single-pass scan of a ledger TSV file (date, amount_cents, category, note).
# A row is valid when it has exactly four tab separated fields, a YYYY-MM-DD
# date, an integer amount_cents and a non-empty category and note. Invalid
# rows are ignored entirely.
# Prints exactly one summary line:
#   rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
# `top` is the category with the most valid rows, ties broken alphabetically.
# With no valid rows the summary is rows=0 sum=0 min=0 max=0 top=-.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    echo "stats: no such file: $file" >&2
    return 2
  fi
  if [ ! -r "$file" ]; then
    echo "stats: cannot read file: $file" >&2
    return 2
  fi

  awk -F'\t' '
    NF != 4 { next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { next }
    $2 !~ /^-?[0-9]+$/ { next }
    $3 == "" || $4 == "" { next }
    {
      rows++
      sum += $2
      counts[$3]++
      amount = $2 + 0
      if (rows == 1 || amount < min) { min = amount; min_text = $2 }
      if (rows == 1 || amount > max) { max = amount; max_text = $2 }
    }
    END {
      top = "-"
      best = -1
      for (category in counts) {
        if (counts[category] > best || (counts[category] == best && category < top)) {
          best = counts[category]
          top = category
        }
      }
      if (rows == 0) { sum = 0; min_text = "0"; max_text = "0" }
      printf "rows=%d sum=%.0f min=%s max=%s top=%s\n", rows + 0, sum + 0, min_text, max_text, top
    }
  ' "$file"
}
