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
# Prints a five line, tab separated summary of the ledger file:
#   rows       number of usable data rows
#   amount     sum of amount_cents over those rows
#   categories number of distinct non-empty categories
#   oldest     smallest date
#   newest     largest date
# Rows without a date or with a non integer amount are skipped, so a
# malformed file yields empty counts instead of an error. A missing file
# yields all zeroes.
stats_file() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf 'rows\t0\namount\t0\ncategories\t0\noldest\t\nnewest\t\n'
    return 0
  fi

  LC_ALL=C awk -F'\t' '
    { sub(/\r$/, "") }
    {
      split($0, f, "\t")
      if (f[1] == "") next
      if (f[2] !~ /^-?[0-9]+$/) next
      rows++
      total += f[2]
      if (f[3] != "") {
        if (!(f[3] in seen)) {
          seen[f[3]] = 1
          ncats++
        }
      }
      if (have == 0) {
        oldest = f[1]
        newest = f[1]
        have = 1
      } else {
        if (f[1] < oldest) oldest = f[1]
        if (f[1] > newest) newest = f[1]
      }
    }
    END {
      printf "rows\t%d\n", rows + 0
      printf "amount\t%d\n", total + 0
      printf "categories\t%d\n", ncats + 0
      printf "oldest\t%s\n", oldest
      printf "newest\t%s\n", newest
    }
  ' "$file"
}
