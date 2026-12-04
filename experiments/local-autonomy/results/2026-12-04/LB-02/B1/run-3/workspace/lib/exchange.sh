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
# original four tab separated fields; a duplicate row is data and is exported
# as well. <outfile> may be any path, missing parent directories are created.
#
# A ledger row that is not a usable row (four fields, an integer amount and a
# non-empty category) is skipped and reported on stderr; it never contributes
# to the checksum. The export refuses to write onto the active ledger: that
# would truncate the file it reads from.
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
  if store_same_path "$outfile" "$ledger" ||
     store_same_path "$outfile" "${LEDGER_PROJECT_ROOT:-.}/data/ledger.tsv"; then
    echo "refusing to export onto the active ledger: $outfile" >&2
    return 2
  fi

  dir="$(dirname "$outfile")"
  if [ ! -d "$dir" ]; then
    mkdir -p "$dir" || { echo "cannot create directory: $dir" >&2; return 1; }
  fi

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
# file without a usable header and for a row that is not a usable row of the
# exported category: such a file cannot be verified, so nothing is imported.
exchange_import_check() {
  local src="$1"
  local header
  local category
  local expected
  local line
  local first=1
  local actual=0
  local count=0
  local dest
  local row
  local re='^# category=(.*) checksum=(-?[0-9]+)$'
  local -a rows=()

  [ -n "$src" ] || { echo "usage: ledger import-check <file>" >&2; return 2; }
  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "import-check: cannot read file: $src" >&2
    return 2
  fi

  header="$(head -n 1 "$src")"
  header="${header%$'\r'}"
  if [[ "$header" =~ $re ]]; then
    category="${BASH_REMATCH[1]}"
    expected="${BASH_REMATCH[2]}"
  else
    echo "checksum-mismatch" >&2
    return 1
  fi
  [ -n "$category" ] || { echo "checksum-mismatch" >&2; return 1; }

  # first pass: every row has to be a usable row of the exported category and
  # the checksum has to match the amounts the file carries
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
  mkdir -p "$(dirname "$dest")" 2>/dev/null || true
  store_prepare_append "$dest"
  if [ "$count" -gt 0 ]; then
    for row in "${rows[@]}"; do
      printf '%s\n' "$row" >> "$dest"
    done
  fi

  printf 'imported=%s\n' "$count"
  return 0
}
