#!/usr/bin/env bash
# calc.sh — aggregation helpers.

# sum_file <file> [category]
# Prints the sum of amount_cents over the rows of <file>.
# When [category] is non-empty only rows whose category column matches it
# exactly are counted; an empty category sums every row.
sum_file() {
  local file="$1"
  local category="${2:-}"
  local line
  local amount
  local row_category
  local note
  local sum=0

  # The "|| [ -n "$line" ]" guard keeps a final row that has no trailing
  # newline from being dropped.
  while IFS=$'\t' read -r line amount row_category note || [ -n "${line:-}" ]; do
    row_category="${row_category%$'\r'}"
    note="${note%$'\r'}"
    [ -n "${amount:-}" ] || continue
    [[ "$amount" =~ ^-?[0-9]+$ ]] || continue
    if [ -n "$category" ] && [ "$row_category" != "$category" ]; then
      continue
    fi
    sum=$((sum + amount))
  done < "$file"

  echo "$sum"
}
