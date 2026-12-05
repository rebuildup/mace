#!/usr/bin/env bash
# export.sh — category export helpers.
#
# An export file is a TSV file made of exactly one header line
#   # category=<category> checksum=<N>
# followed by the exported rows, one per line. <N> is the sum of amount_cents
# over the exported rows (0 when no row matches).

# export_rows <file> <category>
# Prints the rows of <file> whose category matches <category> exactly, as
# tab-separated records terminated by LF. The trailing carriage return of a
# CRLF ledger file is dropped so that exported rows and imported rows are
# normalised identically.
export_rows() {
  local file="$1"
  local category="$2"
  local line

  [ -f "$file" ] || return 0

  while IFS= read -r line || [ -n "$line" ]; do
    [ -n "$line" ] || continue
    parse_row "$line"
    [ "$ROW_CATEGORY" = "$category" ] || continue
    printf '%s\t%s\t%s\t%s\n' "$ROW_DATE" "$ROW_AMOUNT" "$ROW_CATEGORY" "$ROW_NOTE"
  done < "$file"
}

# export_write <category> <outfile> <ledger>
# Writes the export file for <category> to <outfile>, reading the rows from
# <ledger>. Missing parent directories are created. The file is written
# atomically: the content is staged in temporary files next to <outfile> and
# moved into place with mv(1).
export_write() {
  local category="$1"
  local outfile="$2"
  local ledger="$3"
  local dir
  local tmp
  local rows_tmp
  local checksum

  dir="$(dirname "$outfile")"
  mkdir -p "$dir" || return 1

  tmp="$(mktemp "$dir/.ledger-export.XXXXXX")" || return 1
  rows_tmp="$(mktemp "$dir/.ledger-export-rows.XXXXXX")" || { rm -f "$tmp"; return 1; }
  trap 'rm -f "$tmp" "$rows_tmp"' EXIT

  export_rows "$ledger" "$category" > "$rows_tmp"
  checksum="$(rows_sum "$rows_tmp")"

  {
    printf '# category=%s checksum=%s\n' "$category" "$checksum"
    cat "$rows_tmp"
  } > "$tmp"

  mv -f "$tmp" "$outfile"
  rm -f "$rows_tmp"
  trap - EXIT
}
