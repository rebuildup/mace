#!/usr/bin/env bash
# import.sh — verified import of an export file into the active ledger.

# import_check <file>
# Reads a file produced by `ledger export`, verifies the checksum in its
# header against the amounts of the rows the file carries and, when the two
# agree, appends the rows to the active ledger. On success it prints
#
#   imported=<number of appended rows>
#
# A checksum that does not match is reported as `checksum-mismatch` on stderr
# and the ledger is left untouched. A header that is not a
# `# category=<category> checksum=<N>` line, a file that cannot be read and a
# row that is not a well formed ledger row are refused as well; in every
# failure case the ledger is left untouched.
import_check() {
  local file="$1"
  local header rest category expected actual line
  local count=0

  [ -n "$file" ] || { echo "usage: ledger import-check <file>" >&2; return 2; }
  [ -f "$file" ] || { echo "cannot read import file: $file" >&2; return 1; }

  header="$(head -n 1 "$file")"
  header="${header%$'\r'}"
  case "$header" in
    '# category='*) ;;
    *) echo "malformed-header: $header" >&2; return 1 ;;
  esac
  rest="${header#\# category=}"
  case "$rest" in
    *' checksum='*) ;;
    *) echo "malformed-header: $header" >&2; return 1 ;;
  esac
  category="${rest%%' checksum='*}"
  expected="${rest##*' checksum='}"
  [ -n "$category" ] || { echo "malformed-header: $header" >&2; return 1; }
  [[ "$expected" =~ ^-?[0-9]+$ ]] || { echo "malformed-header: $header" >&2; return 1; }

  # first pass: every row has to be a well formed ledger row and the checksum
  # has to match the amounts the file carries
  actual=0
  while IFS= read -r line || [ -n "$line" ]; do
    [ -n "$line" ] || continue
    parse_row "$line" || { echo "invalid-row: $line" >&2; return 1; }
    row_is_valid || { echo "invalid-row: $line" >&2; return 1; }
    if [ "$ROW_CATEGORY" != "$category" ]; then
      printf 'import-check: row category %s does not match the header category %s\n' \
        "$ROW_CATEGORY" "$category" >&2
    fi
    actual=$((actual + ROW_AMOUNT))
    count=$((count + 1))
  done < <(tail -n +2 "$file")

  if [ "$actual" -ne "$expected" ]; then
    echo "checksum-mismatch" >&2
    return 1
  fi

  # second pass: append the rows to the active ledger
  store_prepare_append || { echo "cannot prepare the ledger for appending" >&2; return 1; }
  while IFS= read -r line || [ -n "$line" ]; do
    [ -n "$line" ] || continue
    parse_row "$line" || continue
    store_append_row "$ROW_RAW" "$ROW_TERM"
  done < <(tail -n +2 "$file")

  printf 'imported=%s\n' "$count"
  return 0
}
