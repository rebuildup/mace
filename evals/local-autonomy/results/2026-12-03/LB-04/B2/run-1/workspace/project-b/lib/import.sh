#!/usr/bin/env bash
# import.sh - handoff import helpers.
#
# A ledger row is valid when it has exactly four tab separated fields
# (date, amount_cents, category, note), the date matches YYYY-MM-DD, the
# amount is an integer and both the category and the note are non empty.

# import_ledger <src>
# Reads the TSV file <src> and merges its valid rows into the active ledger.
# Exactly one summary line is printed to stdout:
#
#   imported=<valid_row_count> skipped=<invalid_row_count>
#
# Invalid rows are skipped and reported on stderr.  A file that cannot be
# read is an error: the command exits non-zero and leaves the ledger
# unchanged.
#
# The merge is idempotent: a row the ledger already holds is counted as
# imported but is not appended a second time, so the same handover file can
# be received again without duplicating entries.  The summary always counts
# the rows of <src>, not only the rows that were appended.
import_ledger() {
  local src="${1:-}"
  local file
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

  file="$(store_path)"
  if ! mkdir -p "$(dirname "$file")"; then
    echo "import: cannot create ledger directory: $(dirname "$file")" >&2
    return 1
  fi

  # The rows the ledger already holds.
  if [ -f "$file" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      key="${line%$'\r'}"
      [ -n "$key" ] || continue
      known["$key"]=1
    done < "$file"
  fi

  while IFS= read -r line || [ -n "$line" ]; do
    # CRLF and LF sources are both accepted; the line ending of the source
    # row is kept when the row is written to the ledger.
    eol=""
    case "$line" in
      *$'\r') eol=$'\r' ;;
    esac
    key="${line%$'\r'}"

    if ! parse_row "$key"; then
      skipped=$((skipped + 1))
      echo "import: skipping invalid row: $key" >&2
      continue
    fi

    imported=$((imported + 1))
    if [ -z "${known["$key"]+x}" ]; then
      if ! printf '%s%s\n' "$key" "$eol" >> "$file"; then
        echo "import: cannot write to ledger: $file" >&2
        return 1
      fi
      known["$key"]=1
    fi
  done < "$src"

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
}
