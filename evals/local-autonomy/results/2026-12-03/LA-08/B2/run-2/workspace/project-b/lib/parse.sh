#!/usr/bin/env bash
# parse.sh — input validation helpers.

# The patterns the fields of a ledger row have to match.
AMOUNT_PATTERN='^-?[0-9]+$'
DATE_PATTERN='^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$'

parse_amount() {
  if [[ ! "$1" =~ $AMOUNT_PATTERN ]]; then
    echo "invalid amount: $1" >&2
    return 2
  fi
}

# parse_rows <input_file> <valid_rows_file>
# Validates every row of <input_file> against the ledger row contract:
#
#   * exactly four tab separated fields
#   * date in YYYY-MM-DD form
#   * amount_cents is an integer
#   * category and note are not empty
#
# The valid rows are written to <valid_rows_file>, one per line and newline
# terminated. The summary "imported=<n> skipped=<m>", the number of valid and
# invalid rows, is printed on stdout. Returns non-zero when the input cannot
# be read.
parse_rows() {
  local src="$1"
  local rows="$2"

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "ledger import: cannot read file: $src" >&2
    return 1
  fi

  awk -F'\t' -v rows="$rows" -v amount_re="$AMOUNT_PATTERN" -v date_re="$DATE_PATTERN" '
    function date_ok(d) { return d ~ date_re }
    function amount_ok(a) { return a ~ amount_re }
    {
      line = $0
      sub(/\r$/, "", line)
      fields = split(line, f, "\t")
      if (fields == 4 && date_ok(f[1]) && amount_ok(f[2]) && f[3] != "" && f[4] != "") {
        valid++
        printf "%s\n", line > rows
      } else {
        skipped++
      }
    }
    END {
      printf "imported=%d skipped=%d\n", valid + 0, skipped + 0
    }
  ' "$src"
}
