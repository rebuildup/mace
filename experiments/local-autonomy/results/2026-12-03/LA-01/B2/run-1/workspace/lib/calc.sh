#!/usr/bin/env bash
# calc.sh — aggregation helpers.

# aggregate_file <file> [category]
# Prints "<sum_cents>\t<row_count>" for the rows matching the optional
# category filter. A row counts only when it carries a usable integer
# amount; malformed rows are ignored. Always succeeds, so an empty or
# missing file aggregates to "0\t0".
aggregate_file() {
  local file="$1"
  local category="${2:-}"
  local line
  local amount
  local row_category
  local note
  local sum=0
  local count=0
  local sign
  local magnitude

  if [ -f "$file" ]; then
    while IFS=$'\t' read -r line amount row_category note; do
      [ -n "${amount:-}" ] || continue
      [[ "$amount" =~ ^-?[0-9]+$ ]] || continue
      if [ -n "$category" ] && [ "$row_category" != "$category" ]; then
        continue
      fi
      # bash reads a leading zero as octal, so the amount is forced to base 10
      sign=1
      magnitude="$amount"
      if [ "${magnitude:0:1}" = "-" ]; then
        sign=-1
        magnitude="${magnitude#-}"
      fi
      sum=$((sum + sign * 10#$magnitude))
      count=$((count + 1))
    done < "$file"
  fi

  printf '%s\t%s\n' "$sum" "$count"
}

# sum_file <file> [category]
# Prints the sum of amount_cents. When category is non-empty, only matching
# rows are summed. Returns 1 when a category filter matches no rows.
sum_file() {
  local file="$1"
  local category="${2:-}"
  local aggregate
  local sum
  local count
  aggregate="$(aggregate_file "$file" "$category")"
  sum="${aggregate%%$'\t'*}"
  count="${aggregate##*$'\t'}"
  if [ -n "$category" ] && [ "$count" -eq 0 ]; then
    return 1
  fi
  printf '%s\n' "$sum"
}

# report_file <file> <category>
# Prints "<category>\t<sum_cents>\t<row_count>" for the rows in the given
# category. An unknown category reports a zero total and a zero row count.
report_file() {
  local file="$1"
  local category="$2"
  local aggregate
  local sum=0
  local count=0
  if [ -n "$category" ]; then
    aggregate="$(aggregate_file "$file" "$category")"
    sum="${aggregate%%$'\t'*}"
    count="${aggregate##*$'\t'}"
  fi
  printf '%s\t%s\t%s\n' "$category" "$sum" "$count"
}
