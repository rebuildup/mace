#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# A ledger row is valid only when it has exactly four tab-separated fields,
# the date matches YYYY-MM-DD, amount_cents is an integer and both category
# and note are non-empty. Invalid rows are skipped.

# import_parse_row <line>
# Splits <line> on tab characters into the global array IMPORT_FIELDS.
# Returns 0 when the line has exactly four fields, 1 otherwise.
import_parse_row() {
  local line="$1"
  local tabs
  local rest

  # Tolerate CRLF input files: drop one trailing carriage return.
  line="${line%$'\r'}"

  # Four fields means exactly three tab separators.
  tabs="${line//[!$'\t']/}"
  if [ "${#tabs}" -ne 3 ]; then
    return 1
  fi

  IMPORT_FIELDS=("${line%%$'\t'*}")
  rest="${line#*$'\t'}"
  IMPORT_FIELDS+=("${rest%%$'\t'*}")
  rest="${rest#*$'\t'}"
  IMPORT_FIELDS+=("${rest%%$'\t'*}")
  IMPORT_FIELDS+=("${rest#*$'\t'}")
  return 0
}

# import_rows <file>
# Reads <file>, appends every valid row to the active ledger file and sets
# IMPORTED_COUNT / SKIPPED_COUNT. Returns 1 without touching the ledger when
# <file> cannot be read.
import_rows() {
  local src="$1"
  local line
  local read_ok=1
  local rows=()
  local row

  IMPORTED_COUNT=0
  SKIPPED_COUNT=0

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "import: cannot read file: $src" >&2
    return 1
  fi

  while IFS= read -r line || [ -n "$line" ]; do
    if import_parse_row "$line" &&
      valid_row "${IMPORT_FIELDS[0]}" "${IMPORT_FIELDS[1]}" \
        "${IMPORT_FIELDS[2]}" "${IMPORT_FIELDS[3]}"; then
      row="${IMPORT_FIELDS[0]}"$'\t'"${IMPORT_FIELDS[1]}"$'\t'"${IMPORT_FIELDS[2]}"$'\t'"${IMPORT_FIELDS[3]}"
      rows+=("$row")
    else
      SKIPPED_COUNT=$((SKIPPED_COUNT + 1))
    fi
  done < "$src" || read_ok=0

  if [ "$read_ok" -ne 1 ]; then
    echo "import: cannot read file: $src" >&2
    return 1
  fi

  if [ "${#rows[@]}" -gt 0 ]; then
    if ! store_append_rows "${rows[@]}"; then
      echo "import: cannot write ledger file" >&2
      return 1
    fi
  fi

  IMPORTED_COUNT="${#rows[@]}"
  return 0
}
