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
# terminated. The summary "imported=<valid_rows> skipped=<invalid_rows>" is
# printed on stdout. Returns non-zero when <input_file> cannot be read, so
# the caller can leave the ledger untouched.
parse_rows() {
  local src="$1"
  local rows="$2"

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "ledger import: cannot read file: $src" >&2
    return 1
  fi

  : > "$rows" || return 1

  awk -v rows="$rows" -v amount_re="$AMOUNT_PATTERN" -v date_re="$DATE_PATTERN" '
    {
      line = $0
      sub(/\r$/, "", line)
      fields = split(line, f, "\t")
      if (fields == 4 && f[1] ~ date_re && f[2] ~ amount_re && f[3] != "" && f[4] != "") {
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
