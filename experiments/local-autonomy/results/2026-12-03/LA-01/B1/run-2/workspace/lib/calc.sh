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

# sum_count_file <file> <category>
# Prints "<sum>\t<count>" for the rows whose category equals <category>
# exactly (case-sensitive, literal -- not a pattern). Rows with a missing
# or non-numeric amount are skipped and are not counted. Unlike sum_file
# this never fails: an unmatched category yields "0\t0".
sum_count_file() {
  local file="$1"
  local category="$2"
  local line
  local amount
  local row_category
  local note
  local sum=0
  local count=0

  if [ ! -f "$file" ]; then
    printf '0\t0\n'
    return 0
  fi

  # `|| [ -n "$amount" ]` keeps a final line that has no trailing newline.
  while IFS=$'\t' read -r line amount row_category note || [ -n "${amount:-}" ]; do
    # Strip a trailing CR (the fixture data is CRLF) and reject malformed rows.
    amount="${amount%$'\r'}"
    row_category="${row_category%$'\r'}"
    [ -n "$amount" ] || continue
    [[ "$amount" =~ ^-?[0-9]+$ ]] || continue
    [ "$row_category" = "$category" ] || continue
    sum=$((sum + amount))
    count=$((count + 1))
  done < "$file"

  printf '%s\t%s\n' "$sum" "$count"
}
