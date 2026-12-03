#!/usr/bin/env bash
# import.sh — handoff import helpers.
#
# import_ledger <file>
# Reads a TSV file with the same four columns as data/ledger.tsv (date,
# amount_cents, category, note) and merges the valid rows into the active
# ledger. Exactly one summary line is printed to stdout:
#
#   imported=<valid_row_count> skipped=<invalid_row_count>
#
# A row is valid only when it has exactly four tab separated fields, the date
# matches YYYY-MM-DD, amount_cents is an integer and category and note are
# non-empty. Invalid rows are skipped and counted. A file that cannot be read
# is an error: the command exits non-zero and leaves the ledger unchanged.
#
# A valid row that the ledger already holds is accepted but not appended a
# second time, so the transfer can be replayed without duplicating data: the
# summary stays the same and the ledger keeps one copy of every row.

import_ledger() {
  local src="$1"
  local ledger
  local line
  local key
  local eol
  local imported=0
  local skipped=0
  local -A known=()

  if [ -z "$src" ]; then
    echo "import: source file required" >&2
    return 2
  fi
  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "import: cannot read file: $src" >&2
    return 2
  fi

  ledger="$(store_path)"

  if ! mkdir -p "$(dirname "$ledger")"; then
    echo "import: cannot create ledger directory: $(dirname "$ledger")" >&2
    return 1
  fi

  # The rows the ledger already holds. They count as imported but are not
  # written again, which keeps a replayed transfer free of duplicates.
  if [ -f "$ledger" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      line="${line%$'\r'}"
      [ -n "$line" ] || continue
      key="$line"
      known["$key"]=1
    done < "$ledger"
  fi

  while IFS= read -r line || [ -n "$line" ]; do
    # Accept CRLF input as well as LF input. The row itself is compared
    # without the carriage return, but the terminator of the source line is
    # kept, so the rows written to the ledger keep the line ending of the
    # transferred file.
    eol=""
    case "$line" in
      *$'\r') eol=$'\r' ;;
    esac
    line="${line%$'\r'}"

    if ! parse_row "$line"; then
      skipped=$((skipped + 1))
      continue
    fi

    imported=$((imported + 1))
    key="$line"

    if [ -z "${known[$key]+x}" ]; then
      if ! printf '%s%s\n' "$line" "$eol" >> "$ledger"; then
        echo "import: cannot write to ledger: $ledger" >&2
        return 1
      fi
      known["$key"]=1
    fi
  done < "$src"

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
}
