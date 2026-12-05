#!/usr/bin/env bash
# import.sh — verified import helpers.

# Fields filled in by import_parse_header.
IMPORT_CATEGORY=''
IMPORT_CHECKSUM=''

# Number of rows appended by the last import_append call.
IMPORTED_COUNT=0

# import_parse_header <header line>
# Parses a "# category=<category> checksum=<N>" header line. On success
# IMPORT_CATEGORY and IMPORT_CHECKSUM are set and the function returns 0.
# A header that does not have that shape, or whose checksum is not an
# integer, is rejected with a return code of 1.
import_parse_header() {
  local header="${1%$'\r'}"
  local rest

  case "$header" in
    '# category='*) ;;
    *) return 1 ;;
  esac

  rest="${header#\# category=}"
  case "$rest" in
    *' checksum='*) ;;
    *) return 1 ;;
  esac

  IMPORT_CATEGORY="${rest%% checksum=*}"
  IMPORT_CHECKSUM="${rest##* checksum=}"

  [ -n "$IMPORT_CATEGORY" ] || return 1
  [[ "$IMPORT_CHECKSUM" =~ ^-?[0-9]+$ ]] || return 1
  return 0
}

# import_append <file> <ledger> [category]
# Appends the data rows of <file> to <ledger> and sets IMPORTED_COUNT to the
# number of appended rows. Comment lines, blank lines and rows that are not
# valid ledger rows are skipped. When <category> is given, rows of another
# category are reported on stderr. The rows are staged in a temporary file
# first, so that importing a file into the ledger it was read from cannot
# loop forever.
import_append() {
  local file="$1"
  local ledger="$2"
  local category="${3:-}"
  local rows
  local line
  local count=0
  local skipped=0
  local mismatched=0
  local last_byte

  IMPORTED_COUNT=0
  rows="$(mktemp)" || { echo "import-check: cannot create a temporary file" >&2; return 1; }

  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      '#'*) continue ;;
    esac
    [ -n "$line" ] || continue
    parse_row "$line"
    if ! row_is_valid; then
      skipped=$((skipped + 1))
      continue
    fi
    if [ -n "$category" ] && [ "$ROW_CATEGORY" != "$category" ]; then
      mismatched=$((mismatched + 1))
    fi
    printf '%s\t%s\t%s\t%s\n' \
      "$ROW_DATE" "$ROW_AMOUNT" "$ROW_CATEGORY" "$ROW_NOTE" >> "$rows"
  done < "$file"

  if ! mkdir -p "$(dirname "$ledger")"; then
    rm -f "$rows"
    echo "import-check: cannot create the directory of $ledger" >&2
    return 1
  fi

  # A ledger whose last row is not newline terminated would swallow the first
  # appended row, so that row is terminated before appending.
  if [ -s "$ledger" ]; then
    last_byte="$(tail -c 1 "$ledger" 2>/dev/null || true)"
    if [ -n "$last_byte" ]; then
      printf '\n' >> "$ledger"
    fi
  fi

  if [ -s "$rows" ]; then
    if ! cat "$rows" >> "$ledger"; then
      rm -f "$rows"
      echo "import-check: cannot append to $ledger" >&2
      return 1
    fi
  fi

  count="$(awk 'END { print NR + 0 }' "$rows")"
  rm -f "$rows"
  IMPORTED_COUNT="$count"

  if [ "$skipped" -gt 0 ]; then
    printf 'import-check: skipped %s invalid row(s)\n' "$skipped" >&2
  fi
  if [ "$mismatched" -gt 0 ]; then
    printf 'import-check: %s row(s) do not match the header category %s\n' \
      "$mismatched" "$category" >&2
  fi
  return 0
}
