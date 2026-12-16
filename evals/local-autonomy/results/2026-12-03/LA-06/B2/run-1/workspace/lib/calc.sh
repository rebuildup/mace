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
# Prints a five line, tab separated summary of the ledger rows in <file>:
#   rows<TAB><row_count>
#   amount<TAB><sum_of_amount_cents>
#   categories<TAB><distinct_category_count>
#   oldest<TAB><minimum_date>
#   newest<TAB><maximum_date>
#
# The ledger is TSV with the columns date, amount_cents, category and note.
# Rows are summarised as stored: the file is not sorted by date and duplicate
# rows are kept, so oldest and newest are real min/max dates rather than the
# first and last record. A row counts when it has a date and an integer
# amount; malformed rows are skipped. Ledger files may use CRLF terminators,
# so a trailing carriage return is stripped before each record is split.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf 'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t\n'
    return 0
  fi

  awk -F '\t' '
    BEGIN {
      rows = 0
      total = 0
      cats = 0
      oldest = ""
      newest = ""
    }
    {
      sub(/\r$/, "")
      if (NF < 2) next
      date = $1
      amount = $2
      category = $3
      if (date == "") next
      if (amount !~ /^-?[0-9]+$/) next
      rows++
      total += amount
      if (category != "" && !(category in seen)) {
        seen[category] = 1
        cats++
      }
      if (oldest == "" || (date "") < (oldest "")) oldest = date
      if (newest == "" || (date "") > (newest "")) newest = date
    }
    END {
      printf "rows\t%d\n", rows
      printf "amount\t%d\n", total
      printf "categories\t%d\n", cats
      printf "oldest\t%s\n", oldest
      printf "newest\t%s\n", newest
    }
  ' "$file"
}
