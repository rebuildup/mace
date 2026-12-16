#!/usr/bin/env bash
# calc.sh — aggregation helpers.

# sum_file <file> [category]
# Prints the sum of amount_cents for all rows or the requested category.
sum_file() {
  local file="$1"
  local category="${2:-}"
  local line
  local amount
  local row_category
  local note
  local sum=0

  while IFS=$'\t' read -r line amount row_category note; do
    [ -n "${amount:-}" ] || continue
    [ -z "$category" ] || [ "$row_category" = "$category" ] || continue
    sum=$((sum + amount))
  done < "$file"

  echo "$sum"
}
