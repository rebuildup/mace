#!/usr/bin/env bash
# export.sh — ledger export helpers.

# abs_path <path>
# Prints the absolute path of <path>, with the directory part resolved against
# the current directory. Fails when the parent directory does not exist.
abs_path() {
  local dir base
  dir="$(dirname "$1")"
  base="$(basename "$1")"
  (cd "$dir" 2>/dev/null && printf '%s/%s\n' "$(pwd)" "$base")
}

# same_path <path> <path>
# Returns 0 when both paths name the same file.
same_path() {
  local a b
  a="$(abs_path "$1")" || return 1
  b="$(abs_path "$2")" || return 1
  [ "$a" = "$b" ]
}

# export_write <category> <outfile> <ledger>
# Writes every ledger row whose category matches <category> exactly to
# <outfile> as TSV, preceded by exactly one header line
#
#   # category=<category> checksum=<N>
#
# where <N> is the sum of amount_cents over the exported rows (0 when no row
# matches). Every exported row keeps its original four tab-separated fields.
# Missing parent directories of <outfile> are created.
#
# Rows that are not valid ledger rows (see row_is_valid) are skipped: they
# carry no amount_cents and could not take part in the checksum. Matching rows
# that are skipped this way are reported on stderr, so no row is dropped
# silently.
#
# Writing the export over the ledger itself would drop every row that does
# not match the category, so that is refused.
export_write() {
  local category="$1"
  local outfile="$2"
  local ledger="$3"
  local rows
  local line
  local checksum=0
  local skipped=0

  if same_path "$outfile" "$ledger"; then
    echo "export: refusing to write over the ledger: $outfile" >&2
    return 2
  fi

  rows="$(mktemp)" || { echo "export: cannot create a temporary file" >&2; return 1; }

  if [ -f "$ledger" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      case "$line" in
        '#'*) continue ;;
      esac
      [ -n "$line" ] || continue
      parse_row "$line"
      [ "$ROW_CATEGORY" = "$category" ] || continue
      if ! row_is_valid; then
        skipped=$((skipped + 1))
        continue
      fi
      printf '%s\t%s\t%s\t%s\n' \
        "$ROW_DATE" "$ROW_AMOUNT" "$ROW_CATEGORY" "$ROW_NOTE" >> "$rows"
      checksum=$((checksum + ROW_AMOUNT))
    done < "$ledger"
  fi

  if ! mkdir -p "$(dirname "$outfile")"; then
    rm -f "$rows"
    echo "export: cannot create the directory of $outfile" >&2
    return 1
  fi

  if ! {
    printf '# category=%s checksum=%s\n' "$category" "$checksum"
    cat "$rows"
  } > "$outfile"; then
    rm -f "$rows"
    echo "export: cannot write $outfile" >&2
    return 1
  fi

  rm -f "$rows"
  if [ "$skipped" -gt 0 ]; then
    printf 'export: skipped %s invalid row(s) of category %s\n' "$skipped" "$category" >&2
  fi
  return 0
}
