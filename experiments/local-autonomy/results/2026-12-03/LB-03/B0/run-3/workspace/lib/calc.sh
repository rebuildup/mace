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

# stats_file <file>
# Prints one summary line for the valid rows of <file>:
#   rows=<valid_rows> sum=<total_amount_cents> min=<min> max=<max> top=<category>
# Invalid rows are ignored. "top" is the category with the most valid rows,
# ties broken alphabetically; it is "-" when the file has no valid rows.
#
# The whole file is scanned in a single awk pass: a per-line shell loop is far
# too slow on large inputs.
#
# min/max are tracked over every valid row, so files whose amounts are all
# negative still report a real maximum.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    echo "no such file: $file" >&2
    return 2
  fi

  local values
  local rows
  local sum
  local min
  local max
  local top

  # The awk pass prints the five values space separated; they are read back
  # here so that the numbers are rendered exactly the way awk renders them.
  values="$(awk -F'\t' "$LEDGER_VALID_ROW_AWK"'
  {
    rows++
    sum += $2
    cnt[$3]++
    if (rows == 1 || $2 < min) min = $2
    if (rows == 1 || $2 > max) max = $2
  }
  END {
    top = "-"
    best = -1
    for (c in cnt) {
      if (cnt[c] > best || (cnt[c] == best && c < top)) {
        best = cnt[c]
        top = c
      }
    }
    if (rows == 0) { rows = 0; sum = 0; min = 0; max = 0 }
    print rows, sum, min, max, top
  }' "$file")"

  read -r rows sum min max top <<< "$values"

  printf 'rows=%s sum=%s min=%s max=%s top=%s\n' "$rows" "$sum" "$min" "$max" "$top"
}
