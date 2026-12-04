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

# sum_rows_by_category <file> <category>
# Prints the sum of amount_cents over the rows of <file> whose category
# matches <category> exactly. Never fails: prints 0 when no row matches and
# when <file> does not exist.
#
# The sum is computed with awk so that leading-zero amounts are read as
# decimals; the import side recomputes the checksum the same way, so the two
# can never disagree.
sum_rows_by_category() {
  local file="$1"
  local category="$2"

  if [ ! -f "$file" ]; then
    printf '0\n'
    return 0
  fi

  LEDGER_SUM_CATEGORY="$category" awk '
    BEGIN { FS = "\t"; c = ENVIRON["LEDGER_SUM_CATEGORY"] }
    NF >= 3 && ("" $3) == ("" c) { sum += $2 }
    END { printf "%.0f\n", sum + 0 }
  ' "$file"
}

# sum_import_rows <file>
# Prints the sum of amount_cents over the data rows of an export file.
# The first line is the header and is never counted, so the result never
# depends on the header.
sum_import_rows() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf '0\n'
    return 0
  fi

  awk '
    BEGIN { FS = "\t" }
    NR > 1 && $0 != "" { sum += $2 }
    END { printf "%.0f\n", sum + 0 }
  ' "$file"
}

# read_export_checksum <file>
# Prints the checksum recorded in the header of an export file.
# Returns 1 when the header is missing or malformed.
read_export_checksum() {
  local file="$1"

  if [ ! -f "$file" ]; then
    return 1
  fi

  awk '
    NR == 1 {
      line = $0
      sub(/\r$/, "", line)
      if (line !~ /^# category=.* checksum=-?[0-9]+$/) { exit 1 }
      sub(/^# category=.* checksum=/, "", line)
      print line
      exit
    }
  ' "$file"
}
