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

# sum_category_rows <file> <category>
# Prints the sum of amount_cents over the rows whose category field matches
# <category> exactly. Unlike sum_file this never fails: an unmatched category
# yields 0 instead of a non-zero exit. The category is handed to awk through
# the environment so it is compared literally (no escape processing).
sum_category_rows() {
  local file="$1"
  local category="${2:-}"

  if [ ! -f "$file" ]; then
    echo "0"
    return 0
  fi

  LEDGER_CATEGORY="$category" awk -F '\t' '
    BEGIN { c = ENVIRON["LEDGER_CATEGORY"] }
    NF >= 3 && $3 == c { sum += $2 + 0 }
    END { printf "%d\n", sum + 0 }
  ' "$file"
}
