#!/usr/bin/env bash
# import.sh — guarded TSV import helpers.
#
# Imported rows carry the same four columns as the ledger file: date,
# amount_cents, category and note. A row is accepted only when it holds
# exactly four tab separated fields, the date matches YYYY-MM-DD, the
# amount is an integer and both category and note are non-empty. Every
# other row is skipped.

# import_scan <file> <rows_file>
# Reads the rows of <file> and writes the accepted ones to <rows_file>.
# Prints the number of accepted rows followed by the number of skipped
# rows, separated by a space. Returns non-zero when the file cannot be
# read.
import_scan() {
  local src="$1"
  local rows="$2"

  # The field patterns come from parse.sh, so both the command line
  # parser and the import accept the same values.
  awk -v date_re="$DATE_RE" -v amount_re="$AMOUNT_RE" '
    BEGIN {
      FS = "\t"
      rows = ARGV[2]
      ARGV[2] = ""
    }
    {
      # Tolerate CRLF files: a trailing carriage return would otherwise
      # end up inside the last field.
      sub("\r$", "")

      if (NF == 4 && $1 ~ date_re && $2 ~ amount_re && $3 != "" && $4 != "") {
        print > rows
        accepted++
      } else {
        skipped++
      }
    }
    END { printf "%d %d\n", accepted + 0, skipped + 0 }
  ' "$src" "$rows"
}
