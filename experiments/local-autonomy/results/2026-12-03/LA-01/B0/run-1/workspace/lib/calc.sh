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

# report_rows <category>
# Reads ledger rows from stdin and prints the category, total cents, and count.
report_rows() {
  local category="$1"
  local row_date amount row_category note
  local sum=0 count=0

  while IFS=$'\t' read -r row_date amount row_category note || [ -n "$row_date" ]; do
    [ "$row_category" = "$category" ] || continue
    [[ "$amount" =~ ^-?[0-9]+$ ]] || continue

    # Amounts are decimal cents, including values with leading zeroes.
    if [[ "$amount" == -* ]]; then
      sum=$((sum - 10#${amount#-}))
    else
      sum=$((sum + 10#$amount))
    fi
    count=$((count + 1))
  done

  printf '%s\t%s\t%s\n' "$category" "$sum" "$count"
}
