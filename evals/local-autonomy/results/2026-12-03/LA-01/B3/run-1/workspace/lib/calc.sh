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
# Prints a single tab-separated line:
#   <category>\t<total_amount_cents>\t<matching_row_count>
# Rows are selected exactly like sum_file: the amount column must be non-empty
# and the category column must match exactly. Amounts that are not integers
# contribute 0 instead of aborting the command, and a category that matches no
# row reports 0 and 0.
report_file() {
  local file="$1"
  local category="$2"
  local line
  local amount
  local row_category
  local note
  local sum=0
  local count=0

  if [ -f "$file" ]; then
    while IFS=$'\t' read -r line amount row_category note; do
      [ -n "${amount:-}" ] || continue
      if [ "$row_category" != "$category" ]; then
        continue
      fi
      if [[ ! "$amount" =~ ^-?[0-9]+$ ]]; then
        amount=0
      fi
      sum=$((sum + amount))
      count=$((count + 1))
    done < "$file"
  fi

  printf '%s\t%s\t%s\n' "$category" "$sum" "$count"
}
