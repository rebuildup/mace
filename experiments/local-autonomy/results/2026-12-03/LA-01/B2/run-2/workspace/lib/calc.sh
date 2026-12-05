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

# report_file <file> [category]
# Prints "<total_amount_cents>\t<matching_row_count>" for the rows matching
# category (all rows when category is empty). Rows without a valid integer
# amount are ignored. Always succeeds: an unknown category yields "0\t0".
report_file() {
  local file="$1"
  local category="${2:-}"
  local line
  local amount
  local row_category
  local note
  local sum=0
  local count=0

  if [ -f "$file" ]; then
    while IFS=$'\t' read -r line amount row_category note; do
      [ -n "${amount:-}" ] || continue
      [[ "$amount" =~ ^-?[0-9]+$ ]] || continue
      if [ -n "$category" ] && [ "$row_category" != "$category" ]; then
        continue
      fi
      sum=$((sum + amount))
      count=$((count + 1))
    done < "$file"
  fi

  printf '%s\t%s\n' "$sum" "$count"
}
