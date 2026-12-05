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

# rows_sum <file> [category]
# Prints the sum of amount_cents over the data rows of <file>. When <category>
# is given and non-empty, only the rows whose category matches exactly are
# summed. Comment lines (a leading '#') and rows whose amount is not an
# integer carry no checksum value and are ignored. Always prints a number and
# returns 0, so it is safe to call under `set -e`.
rows_sum() {
  local file="$1"
  local category="${2:-}"
  local line
  local sum=0

  if [ ! -f "$file" ]; then
    printf '0\n'
    return 0
  fi

  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      '#'*) continue ;;
    esac
    parse_row "$line"
    [ -n "$ROW_AMOUNT" ] || continue
    [[ "$ROW_AMOUNT" =~ ^-?[0-9]+$ ]] || continue
    if [ -n "$category" ] && [ "$ROW_CATEGORY" != "$category" ]; then
      continue
    fi
    sum=$((sum + ROW_AMOUNT))
  done < "$file"

  printf '%s\n' "$sum"
}
