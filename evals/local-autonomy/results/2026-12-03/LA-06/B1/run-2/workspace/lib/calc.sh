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
# Prints five tab-separated lines describing the ledger contents:
#   rows      - number of non-blank records (duplicates included)
#   amount    - sum of amount_cents (raw cents, never divided by 100)
#   categories- distinct non-empty category values
#   oldest    - smallest date column value (ISO dates compare as strings)
#   newest    - largest date column value
# A missing file yields zero counts with empty dates and exit status 0.
# The awk program is kept on a single line: the checkout uses CRLF, and a
# multi-line program would carry stray CR characters into the awk source.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf 'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t\n'
    return 0
  fi

  LC_ALL=C awk -F '\t' '{ sub(/\r$/, "") } NF == 0 { next } { rows++; if ($2 ~ /^-?[0-9]+$/) amount += $2; if ($3 != "") { if (!($3 in cats)) { cats[$3] = 1; ncat++ } } if ($1 != "") { if (oldest == "" || ($1 "") < (oldest "")) oldest = $1; if (newest == "" || ($1 "") > (newest "")) newest = $1 } } END { printf "rows\t%d\namount\t%d\ncategories\t%d\noldest\t%s\nnewest\t%s\n", rows + 0, amount + 0, ncat + 0, oldest, newest }' "$file"
}
