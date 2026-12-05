#!/usr/bin/env bash
# parse.sh — input validation helpers.

parse_amount() {
  if [[ ! "$1" =~ ^-?[0-9]+$ ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_import_rows <src> <out>
# Reads the ledger rows of <src> and writes every valid row to <out>, one row
# per line and with a single trailing CR removed.  A row is valid when it has
# exactly four tab separated fields, a YYYY-MM-DD date, an integer amount_cents
# and a non empty category and note.
# Prints "imported=<n> skipped=<m>" on stdout and returns non-zero when <src>
# cannot be read; in that case <out> is left empty.
parse_import_rows() {
  local src="$1"
  local out="$2"
  awk -v out="$out" '
    function normalize(line,   fields, count) {
      sub(/\r$/, "", line)
      count = split(line, fields, "\t")
      if (count != 4) return ""
      if (fields[1] !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) return ""
      if (fields[2] !~ /^-?[0-9]+$/) return ""
      if (fields[3] == "") return ""
      if (fields[4] == "") return ""
      return fields[1] "\t" fields[2] "\t" fields[3] "\t" fields[4]
    }
    {
      row = normalize($0)
      if (row != "") {
        print row > out
        imported++
      } else {
        skipped++
      }
    }
    END {
      printf "imported=%d skipped=%d\n", imported + 0, skipped + 0
    }
  ' "$src"
}
