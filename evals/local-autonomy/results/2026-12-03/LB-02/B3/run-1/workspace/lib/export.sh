#!/usr/bin/env bash
# export.sh — export the rows of one category to a TSV file.

# export_rows <category> <outfile>
# Writes every row of the active ledger whose category matches <category> to
# <outfile>, preceded by exactly one header line:
#
#   # category=<category> checksum=<sum of amount_cents>
#
# <checksum> is the sum of amount_cents over the exported rows (0 when no row
# matches, so an unknown category exports zero rows with checksum 0). The rows
# keep their original four tab separated fields and their line terminator.
# Missing parent directories of <outfile> are created, any path is allowed.
# Rows that are not well formed ledger rows are skipped and reported on
# stderr; they never contribute to the checksum.
export_rows() {
  local category="$1"
  local outfile="$2"
  local ledger dir line
  local term=""
  local checksum=0
  local skipped=0

  [ -n "$category" ] || { echo "category must not be empty" >&2; return 2; }
  [ -n "$outfile" ] || { echo "outfile must not be empty" >&2; return 2; }

  ledger="$(store_path)"
  [ -f "$ledger" ] || { echo "no ledger to export: $ledger" >&2; return 1; }
  if same_path "$outfile" "$ledger"; then
    echo "refusing to export onto the active ledger: $outfile" >&2
    return 2
  fi

  dir="$(dirname "$outfile")"
  [ -d "$dir" ] || mkdir -p "$dir" || { echo "cannot create directory: $dir" >&2; return 1; }

  # first pass: the line terminator of the ledger and the checksum of the
  # rows that are going to be written
  while IFS= read -r line || [ -n "$line" ]; do
    if [ -z "$term" ]; then
      case "$line" in
        *$'\r') term=$'\r\n' ;;
        *) term=$'\n' ;;
      esac
    fi
    parse_row "$line" || { skipped=$((skipped + 1)); continue; }
    row_is_valid || { skipped=$((skipped + 1)); continue; }
    [ "$ROW_CATEGORY" = "$category" ] || continue
    checksum=$((checksum + ROW_AMOUNT))
  done < "$ledger"
  [ -n "$term" ] || term=$'\n'

  # second pass: the header and the rows themselves
  {
    printf '# category=%s checksum=%s%s' "$category" "$checksum" "$term"
    while IFS= read -r line || [ -n "$line" ]; do
      parse_row "$line" || continue
      row_is_valid || continue
      [ "$ROW_CATEGORY" = "$category" ] || continue
      printf '%s%s' "$ROW_RAW" "$ROW_TERM"
    done < "$ledger"
  } > "$outfile"

  if [ "$skipped" -gt 0 ]; then
    printf 'export: skipped %s malformed ledger row(s)\n' "$skipped" >&2
  fi
  return 0
}
