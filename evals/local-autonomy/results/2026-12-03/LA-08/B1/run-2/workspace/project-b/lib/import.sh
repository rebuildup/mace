#!/usr/bin/env bash
# import.sh — handoff import helpers.

# import_row_split <line>
# Splits <line> on TAB into exactly four fields, keeping empty fields as
# empty strings. A plain `IFS=$'\t' read` cannot be used here: TAB is IFS
# whitespace, so it collapses empty fields and shifts the remaining ones
# (a row with an empty category would be read as a valid row). The fields
# are cut out by hand and the number of TABs is counted first, so a row
# with more or fewer than three TABs is rejected.
#
# On success the fields are returned in ROW_1..ROW_4, on failure the
# function returns 1.
import_row_split() {
  local line="$1"
  local rest="$line"
  local tabs="${line//[!$'\t']/}"

  if [ "${#tabs}" -ne 3 ]; then
    return 1
  fi

  ROW_1="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_2="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_3="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_4="$rest"
  return 0
}

# import_row_valid <line>
# Returns 0 when <line> is a valid ledger row, otherwise returns 1.
# On success ROW_1..ROW_4 hold the parsed fields.
import_row_valid() {
  ROW_1=""
  ROW_2=""
  ROW_3=""
  ROW_4=""
  import_row_split "$1" || return 1
  is_date "$ROW_1" || return 1
  is_amount "$ROW_2" || return 1
  [ -n "$ROW_3" ] || return 1
  [ -n "$ROW_4" ] || return 1
  return 0
}

# import_ledger_eol <ledger_file>
# Sets IMPORT_EOL to the line ending the ledger file uses (CRLF when the
# file ends with CRLF, LF otherwise), so imported rows keep the style of
# the ledger they are appended to.
import_ledger_eol() {
  local file="$1"
  local tail_bytes
  IMPORT_EOL=$'\n'
  [ -s "$file" ] || return 0
  tail_bytes="$(tail -c 2 "$file" | od -An -tx1 | tr -d ' \n')"
  case "$tail_bytes" in
    *0d0a) IMPORT_EOL=$'\r\n' ;;
  esac
  return 0
}

# import_ledger <src>
# Merges the valid rows of the TSV file <src> into the active ledger and
# prints exactly one summary line on stdout:
#
#   imported=<valid_row_count> skipped=<invalid_row_count>
#
# A row is valid when it has exactly four tab separated fields, the date
# has the YYYY-MM-DD shape, the amount is an integer and category and note
# are non-empty. Invalid rows are skipped and counted. Valid rows are
# appended in the order of <src>, without deduplication and without
# reordering, keeping the date the row carries.
#
# When <src> cannot be read the command exits non-zero and the ledger is
# left unchanged.
import_ledger() {
  local src="${1-}"
  local file
  local line
  local row
  local imported=0
  local skipped=0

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

  import_ledger_eol "$file"

  while IFS= read -r line || [ -n "$line" ]; do
    # A trailing CR belongs to the line ending, not to the row.
    row="${line%$'\r'}"
    if import_row_valid "$row"; then
      printf '%s\t%s\t%s\t%s%s' "$ROW_1" "$ROW_2" "$ROW_3" "$ROW_4" "$IMPORT_EOL" >> "$file"
      imported=$((imported + 1))
    else
      skipped=$((skipped + 1))
      echo "import: skipping invalid row: $row" >&2
    fi
  done < "$src"

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
}
