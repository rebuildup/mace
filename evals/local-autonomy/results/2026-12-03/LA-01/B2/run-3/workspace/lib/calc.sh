#!/usr/bin/env bash
# calc.sh — aggregation helpers.

# aggregate_file <file> [category]
# Aggregates amount_cents over the rows of <file>. When category is non-empty
# only matching rows are aggregated. Results are left in the globals AGG_SUM
# (total amount_cents) and AGG_COUNT (number of matching rows).
aggregate_file() {
  local file="$1"
  local category="${2:-}"
  local line
  local amount
  local row_category
  local note

  AGG_SUM=0
  AGG_COUNT=0

  [ -f "$file" ] || return 0

  while IFS=$'\t' read -r line amount row_category note; do
    [ -n "${amount:-}" ] || continue
    if [ -n "$category" ] && [ "$row_category" != "$category" ]; then
      continue
    fi
    AGG_SUM=$((AGG_SUM + amount))
    AGG_COUNT=$((AGG_COUNT + 1))
  done < "$file"
}

# sum_file <file> [category]
# Prints the sum of amount_cents. When category is non-empty, only matching
# rows are summed. Returns 1 when a category filter matches no rows.
sum_file() {
  local file="$1"
  local category="${2:-}"

  aggregate_file "$file" "$category"

  if [ -n "$category" ] && [ "$AGG_COUNT" -eq 0 ]; then
    return 1
  fi
  echo "$AGG_SUM"
}

# report_file <file> <category>
# Prints one tab-separated line: "<category>\t<total_cents>\t<row_count>".
# A category without matching rows reports 0 and 0.
report_file() {
  local file="$1"
  local category="$2"

  aggregate_file "$file" "$category"

  printf '%s\t%s\t%s\n' "$category" "$AGG_SUM" "$AGG_COUNT"
}
