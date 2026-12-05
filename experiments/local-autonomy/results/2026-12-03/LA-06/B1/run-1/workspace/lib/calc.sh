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
# Prints aggregate statistics for a ledger file as five tab separated lines:
#   rows<TAB><row count>
#   amount<TAB><sum of amount_cents>
#   categories<TAB><number of distinct categories>
#   oldest<TAB><earliest date>
#   newest<TAB><latest date>
# Blank lines are skipped. A row with a missing or malformed amount still counts
# as a row but contributes nothing to the amount total, and a row with a missing
# category or date contributes nothing to the category or date totals. Dates are
# ISO (YYYY-MM-DD) so they are compared as plain strings, and line endings may be
# LF or CRLF. A missing or empty file yields zeros with empty dates.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf 'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t\n'
    return 0
  fi

  LC_ALL=C awk -F '\t' '
    BEGIN { rows = 0; sum = 0; categories = 0; oldest = ""; newest = "" }
    {
      line = $0
      sub(/\r$/, "", line)
      if (line == "") next
      n = split(line, field, "\t")
      rows++
      if (n >= 2 && field[2] ~ /^-?[0-9]+$/) sum += field[2]
      if (n >= 3 && field[3] != "" && !(field[3] in seen)) {
        seen[field[3]] = 1
        categories++
      }
      if (n >= 1 && field[1] != "") {
        d = field[1]
        if (oldest == "" || d < oldest) oldest = d
        if (newest == "" || d > newest) newest = d
      }
    }
    END {
      printf "rows\t%d\n", rows
      printf "amount\t%d\n", sum
      printf "categories\t%d\n", categories
      printf "oldest\t%s\n", oldest
      printf "newest\t%s\n", newest
    }
  ' "$file"
}
