#!/usr/bin/env bash
# calc.sh — aggregation helpers.

# stats_file <file>
# Prints five tab separated summary lines for the ledger file:
#
#   rows<TAB><number of ledger rows>
#   amount<TAB><sum of amount_cents>
#   categories<TAB><number of distinct categories>
#   oldest<TAB><earliest date>
#   newest<TAB><latest date>
#
# The ledger format is one record per line, tab separated:
#   date<TAB>amount_cents<TAB>category<TAB>note
# Records without a usable date and amount (blank lines, header lines,
# malformed records) are ignored. A record without a category still counts as
# a row and still contributes its amount, but it adds no category.
stats_file() {
  local file="$1"

  # Missing ledger: report an empty ledger instead of failing.
  [ -f "$file" ] || file=/dev/null

  # LC_ALL=C keeps the date comparison a plain byte comparison.
  LC_ALL=C awk -F '\t' '
    {
      # Tolerate CRLF ledgers: drop a trailing carriage return.
      sub(/\r$/, "")

      date = $1
      amount = $2
      category = $3

      if (date !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) next
      if (amount !~ /^-?[0-9]+$/) next

      rows++
      sum += amount

      if (category != "" && !(category in categories)) {
        categories[category] = 1
        category_count++
      }

      if (oldest == "" || date < oldest) oldest = date
      if (newest == "" || date > newest) newest = date
    }
    END {
      printf "rows\t%d\n", rows + 0
      printf "amount\t%d\n", sum + 0
      printf "categories\t%d\n", category_count + 0
      printf "oldest\t%s\n", oldest
      printf "newest\t%s\n", newest
    }
  ' "$file"
}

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
