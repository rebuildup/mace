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
# Prints five tab-separated lines describing the ledger rows in <file>:
#   rows       number of well-formed rows
#   amount     sum of amount_cents over those rows
#   categories number of distinct categories over those rows
#   oldest     earliest date over those rows
#   newest     latest date over those rows
# A row is well-formed when it has exactly four tab-separated fields, a date
# of the form YYYY-MM-DD, an integer amount_cents, and a non-empty category
# and note. Blank and malformed lines are ignored, so all five values always
# describe the same set of rows. Dates of that form sort chronologically, so
# plain string comparison yields the oldest and the newest date.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    echo "ledger file not found: $file" >&2
    return 1
  fi

  awk -F '\t' '
    {
      sub(/\r$/, "")
      if (NF != 4) next
      if ($1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) next
      if ($2 !~ /^-?[0-9]+$/) next
      if ($3 == "" || $4 == "") next
      rows++
      amount += $2
      if (!($3 in categories)) {
        categories[$3] = 1
        category_count++
      }
      date = $1 ""
      if (oldest == "" || date < oldest) oldest = date
      if (newest == "" || date > newest) newest = date
    }
    END {
      printf "rows\t%d\n", rows + 0
      printf "amount\t%d\n", amount + 0
      printf "categories\t%d\n", category_count + 0
      printf "oldest\t%s\n", oldest
      printf "newest\t%s\n", newest
    }
  ' "$file"
}
