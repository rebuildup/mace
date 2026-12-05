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

# report_file <file> <category>
# Prints "<sum_cents>\t<matching_row_count>" on a single line. Only rows whose
# category matches <category> exactly are counted, and only rows with a
# non-empty amount are summed — so the sum always equals what sum_file
# reports for the same category. Unlike sum_file, this always returns 0
# (a category that matches nothing yields "0\t0", not a failure).
report_file() {
  local file="$1"
  local category="$2"
  local line
  local amount
  local row_category
  local note
  local sum=0
  local count=0

  # An empty category matches nothing, and a missing file has no rows.
  if [ -z "$category" ] || [ ! -f "$file" ]; then
    printf '0\t0\n'
    return 0
  fi

  while IFS=$'\t' read -r line amount row_category note; do
    # The data file may use CRLF endings, which leave a trailing \r on the
    # last field; strip it so the amount stays numeric and the category
    # compares cleanly.
    amount="${amount%$'\r'}"
    [ -n "$amount" ] || continue
    row_category="${row_category%$'\r'}"
    [ "$row_category" = "$category" ] || continue
    sum=$((sum + amount))
    count=$((count + 1))
  done < "$file"

  printf '%s\t%s\n' "$sum" "$count"
  return 0
}
