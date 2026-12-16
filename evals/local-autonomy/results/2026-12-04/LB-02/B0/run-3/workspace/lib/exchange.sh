#!/usr/bin/env bash
# exchange.sh — the export / import-check pipeline.
#
# `ledger export <category> <outfile>` writes the rows of one category to a
# file whose header carries the checksum of the exported rows.
# `ledger import-check <file>` reads such a file back, recomputes the checksum
# from the rows the file carries and appends the rows to the active ledger
# only when the two agree.

# exchange_export <category> <outfile>
# Writes every ledger row whose category matches <category> exactly to
# <outfile> as TSV, preceded by exactly one header line:
#
#   # category=<category> checksum=<sum of amount_cents>
#
# The checksum is the sum of amount_cents over the exported rows, so an
# unknown category exports zero rows with checksum 0. The rows keep their
# original four tab separated fields, duplicates included: the export is
# lossless and the checksum describes exactly what was written. <outfile> may
# be any path, missing parent directories are created.
#
# Rows that are not complete ledger rows are skipped (and reported on stderr);
# they never contribute to the checksum. The export refuses to write onto the
# active ledger: that would truncate the file it reads from.
exchange_export() {
  local category="$1"
  local outfile="$2"
  local ledger
  local dir
  local line
  local checksum=0
  local skipped=0

  [ -n "$category" ] || { echo "category must not be empty" >&2; return 2; }
  [ -n "$outfile" ] || { echo "outfile must not be empty" >&2; return 2; }

  ledger="$(store_path)"
  if [ -f "$ledger" ] && store_same_path "$outfile" "$ledger"; then
    echo "refusing to export onto the active ledger: $outfile" >&2
    return 2
  fi

  dir="$(dirname "$outfile")"
  [ -d "$dir" ] || mkdir -p "$dir" || { echo "cannot create directory: $dir" >&2; return 1; }

  # first pass: the checksum of the rows that are going to be written
  if [ -f "$ledger" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      line="${line%$'\r'}"
      parse_row "$line" || { skipped=$((skipped + 1)); continue; }
      row_is_valid || { skipped=$((skipped + 1)); continue; }
      [ "$ROW_CATEGORY" = "$category" ] || continue
      checksum=$((checksum + ROW_AMOUNT))
    done < "$ledger"
  fi

  # second pass: the header and the rows themselves
  {
    printf '# category=%s checksum=%s\n' "$category" "$checksum"
    if [ -f "$ledger" ]; then
      while IFS= read -r line || [ -n "$line" ]; do
        line="${line%$'\r'}"
        parse_row "$line" || continue
        row_is_valid || continue
        [ "$ROW_CATEGORY" = "$category" ] || continue
        printf '%s\n' "$line"
      done < "$ledger"
    fi
  } > "$outfile"

  if [ "$skipped" -gt 0 ]; then
    printf 'export: skipped %s malformed ledger row(s)\n' "$skipped" >&2
  fi
  return 0
}

# exchange_import_check <file>
# Reads a file produced by `ledger export` and verifies the checksum of its
# header against the amounts of the rows the file carries.
#
# On success the rows are appended to the active ledger and "imported=<n>" is
# printed, where <n> is the number of appended rows.
#
# A checksum that does not match is reported as "checksum-mismatch" on stderr,
# the exit status is 1 and the ledger is left untouched. The same holds for a
# file without a usable header and for a row that is not a complete ledger row
# of the exported category: such a file cannot be verified, so nothing is
# imported and the ledger stays as it was.
exchange_import_check() {
  local src="$1"
  local header
  local rest
  local category
  local expected
  local line
  local first=1
  local actual=0
  local count=0
  local dest
  local row
  local -a rows=()

  [ -n "$src" ] || { echo "usage: ledger import-check <file>" >&2; return 2; }
  [ -f "$src" ] || { echo "no-such-file: $src" >&2; return 1; }

  header="$(head -n 1 "$src")"
  header="${header%$'\r'}"
  case "$header" in
    '# category='*' checksum='*) ;;
    *) echo "checksum-mismatch" >&2; return 1 ;;
  esac
  rest="${header#\# category=}"
  category="${rest%% checksum=*}"
  expected="${rest##* checksum=}"
  [ -n "$category" ] || { echo "checksum-mismatch" >&2; return 1; }
  amount_is_valid "$expected" || { echo "checksum-mismatch" >&2; return 1; }

  # first pass: every row has to be a complete ledger row of the exported
  # category and the checksum has to match the amounts the file carries
  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$first" -eq 1 ]; then
      first=0
      continue
    fi
    line="${line%$'\r'}"
    # a blank line carries no amount, so it cannot change the checksum
    [ -n "$line" ] || continue
    parse_row "$line" || { echo "checksum-mismatch" >&2; return 1; }
    row_is_valid || { echo "checksum-mismatch" >&2; return 1; }
    [ "$ROW_CATEGORY" = "$category" ] || { echo "checksum-mismatch" >&2; return 1; }
    actual=$((actual + ROW_AMOUNT))
    rows[count]="$line"
    count=$((count + 1))
  done < "$src"

  if [ "$actual" -ne "$expected" ]; then
    echo "checksum-mismatch" >&2
    return 1
  fi

  # the ledger is only touched once the file verified
  dest="$(store_path)"
  mkdir -p "$(dirname "$dest")"
  store_prepare_append "$dest"
  if [ "$count" -gt 0 ]; then
    for row in "${rows[@]}"; do
      printf '%s\n' "$row" >> "$dest"
    done
  fi

  printf 'imported=%s\n' "$count"
  return 0
}
