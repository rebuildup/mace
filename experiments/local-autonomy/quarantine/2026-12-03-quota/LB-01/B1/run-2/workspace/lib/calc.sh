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

  # The last record of a ledger may have no line break (see lib/import.sh), so
  # the read is not stopped by the end of the file alone.
  while IFS=$'\t' read -r line amount row_category note || [ -n "${line:-}" ]; do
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
