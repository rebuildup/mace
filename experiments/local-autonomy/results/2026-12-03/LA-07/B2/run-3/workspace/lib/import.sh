#!/usr/bin/env bash
# import.sh — guarded TSV import helpers.
#
# A row of the import file is valid only when it has exactly four
# tab-separated fields (date, amount_cents, category, note), the date
# matches YYYY-MM-DD, the amount is an integer and the category and the
# note are not empty. Valid rows are appended to the active ledger, every
# other row is skipped and counted.
#
# The accepted field shapes come from parse.sh, which bin/ledger sources
# before this file, so the command line parser and the importer agree on
# what a valid amount and a valid date look like.

# import_scan <source> <rows_file>
# Copies the valid rows of <source> into <rows_file> and prints the number
# of imported and skipped rows separated by a space. Returns non-zero when
# <source> cannot be read.
import_scan() {
  local src="$1"
  local rows="$2"

  # The row pattern is matched against the whole line, so a row with a
  # missing, an empty or an extra field can never match. awk does the row
  # pass because it keeps empty fields apart, while "read" collapses them.
  #
  # The pattern and the staging path travel through the environment: awk
  # interprets backslash escapes in a "-v" assignment, and a path may
  # contain them. The source is read from stdin so that a file name
  # starting with a dash is not mistaken for an option.
  LEDGER_IMPORT_ROW_RE="$ROW_RE" \
  LEDGER_IMPORT_ROWS_FILE="$rows" \
  awk '
    BEGIN {
      row_re = ENVIRON["LEDGER_IMPORT_ROW_RE"]
      rows_file = ENVIRON["LEDGER_IMPORT_ROWS_FILE"]
    }
    {
      line = $0

      # A CRLF file ends every row with a carriage return. It belongs to
      # the line ending, not to the note.
      if (substr(line, length(line), 1) == "\r") {
        line = substr(line, 1, length(line) - 1)
      }

      if (line ~ row_re) {
        print line > rows_file
        valid++
      } else {
        skipped++
      }
    }
    END {
      printf "%d %d\n", valid + 0, skipped + 0
    }
  ' < "$src"
}

# import_file <source>
# Appends the valid rows of <source> to the active ledger and prints the
# summary line "imported=<rows> skipped=<rows>". Returns 2 and leaves the
# ledger unchanged when <source> cannot be read.
import_file() {
  local src="$1"

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    printf 'import: cannot read file: %s\n' "$src" >&2
    return 2
  fi

  (
    # The accepted rows are staged first and the ledger is only touched
    # afterwards, so a file that cannot be read leaves the ledger unchanged.
    local stage
    local counts
    local imported
    local skipped

    stage="$(mktemp "${TMPDIR:-/tmp}/ledger-import.XXXXXX")" || {
      printf 'import: cannot create a temporary file\n' >&2
      exit 2
    }
    trap 'rm -f "$stage"' EXIT

    if ! counts="$(import_scan "$src" "$stage")"; then
      printf 'import: cannot read file: %s\n' "$src" >&2
      exit 2
    fi

    imported="${counts%% *}"
    skipped="${counts#* }"
    if ! [[ "$imported" =~ ^[0-9]+$ ]] || ! [[ "$skipped" =~ ^[0-9]+$ ]]; then
      printf 'import: cannot read file: %s\n' "$src" >&2
      exit 2
    fi

    if [ "$imported" -gt 0 ] && ! store_append_rows "$stage"; then
      printf 'import: cannot write to the ledger\n' >&2
      exit 2
    fi

    printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
  )
}
