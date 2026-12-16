#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# row_filter <src> <dst> <counts>
# Writes the valid ledger rows of <src> to <dst>, one row per line, and
# writes the number of valid and invalid rows to <counts> as "<valid>
# <invalid>".
#
# A row is valid when it has exactly four tab-separated fields (date,
# amount_cents, category, note), a YYYY-MM-DD date, an integer amount_cents
# and a non-empty category and note. This is the rule the fixture's
# data/import-sample.tsv exercises: two valid rows and two invalid rows.
row_filter() {
  local src="$1"
  local dst="$2"
  local counts="$3"

  awk -F'\t' -v counts="$counts" '
    function valid_row() {
      return (NF == 4 &&
              $1 ~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ &&
              $2 ~ /^-?[0-9]+$/ &&
              $3 != "" && $4 != "")
    }
    { if (valid_row()) { print; valid++ } else { invalid++ } }
    END { printf "%d %d\n", valid + 0, invalid + 0 > counts }
  ' "$src" > "$dst"
}
