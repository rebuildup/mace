#!/usr/bin/env bash
# exchange.sh — the export / import-check pipeline.
#
# `ledger export <category> <outfile>` writes the rows of one category to a
# file whose header carries the checksum of the exported rows.
# `ledger import-check <file>` reads such a file back, recomputes the checksum
# from the rows the file carries and appends the rows to the active ledger
# only when the two agree.
#
# Both commands are written so that an interrupted run never leaves a half
# written result behind: the export is staged in a temporary file and renamed
# into place, and the import appends the verified rows with a single write.

# exchange_export <category> <outfile>
# Writes every ledger row whose category matches <category> exactly to
# <outfile> as TSV, preceded by exactly one header line:
#
#   # category=<category> checksum=<sum of amount_cents>
#
# The checksum is the sum of amount_cents over the exported rows, so an
# unknown category exports zero rows with checksum 0. The rows keep their
# original four tab separated fields. <outfile> may be any path, missing
# parent directories are created.
#
# Rows that are not complete ledger rows are skipped (and reported on
# stderr); they never contribute to the checksum. The export refuses to write
# onto the active ledger: that would truncate the file it reads from.
exchange_export() {
  local category="$1"
  local outfile="$2"
  local ledger
  local dir
  local body
  local staged
  local line
  local amount
  local checksum=0
  local skipped=0

  [ -n "$category" ] || { echo "category must not be empty" >&2; return 2; }
  [ -n "$outfile" ] || { echo "outfile must not be empty" >&2; return 2; }

  ledger="$(store_path)"
  dir="$(dirname "$outfile")"
  mkdir -p "$dir" || { echo "cannot create directory: $dir" >&2; return 1; }

  if store_same_file "$ledger" "$outfile"; then
    echo "refusing to export onto the active ledger: $outfile" >&2
    return 2
  fi

  # the rows are collected first: the header needs the checksum, which is
  # only known once every row has been seen
  body="$(mktemp "${TMPDIR:-/tmp}/ledger-export-rows.XXXXXX")" || {
    echo "cannot create temporary file" >&2
    return 1
  }
  staged="$(mktemp "$dir/.ledger-export.XXXXXX")" || {
    rm -f "$body"
    echo "cannot create temporary file" >&2
    return 1
  }

  if [ -f "$ledger" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      [ -n "$line" ] || continue
      parse_row "$line" || { skipped=$((skipped + 1)); continue; }
      row_is_valid || { skipped=$((skipped + 1)); continue; }
      [ "$ROW_CATEGORY" = "$category" ] || continue
      amount="$(amount_to_int "$ROW_AMOUNT")" || continue
      checksum=$((checksum + amount))
      printf '%s\n' "$ROW_RAW" >> "$body"
    done < "$ledger"
  fi

  {
    printf '# category=%s checksum=%s\n' "$category" "$checksum"
    cat "$body"
  } > "$staged"

  rm -f "$body"
  mv "$staged" "$outfile" || { rm -f "$staged"; return 1; }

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
# file without a usable header, for a row that is not a complete ledger row
# and for a row of another category than the header: such a file cannot be
# verified, so nothing is imported.
exchange_import_check() {
  local src="$1"
  local header=""
  local rest
  local category
  local expected
  local line
  local skip_header=1
  local actual=0
  local count=0
  local amount
  local body

  [ -n "$src" ] || { echo "usage: ledger import-check <file>" >&2; return 2; }
  [ -f "$src" ] || { echo "no-such-file: $src" >&2; return 1; }

  # the header carries the category and the checksum of the exported rows
  while IFS= read -r line || [ -n "$line" ]; do
    header="${line%$'\r'}"
    break
  done < "$src"
  case "$header" in
    "# category="*" checksum="*) ;;
    *)
      echo "checksum-mismatch" >&2
      return 1
      ;;
  esac
  rest="${header#\# category=}"
  category="${rest%% checksum=*}"
  expected="${rest##* checksum=}"
  if [ -z "$category" ] || ! amount_is_valid "$expected"; then
    echo "checksum-mismatch" >&2
    return 1
  fi
  expected="$(amount_to_int "$expected")" || {
    echo "checksum-mismatch" >&2
    return 1
  }

  # every row has to be a complete ledger row of the exported category and
  # the checksum has to match the amounts the file carries
  body="$(mktemp "${TMPDIR:-/tmp}/ledger-import-rows.XXXXXX")" || {
    echo "cannot create temporary file" >&2
    return 1
  }
  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$skip_header" -eq 1 ]; then
      skip_header=0
      continue
    fi
    [ -n "$line" ] || continue
    parse_row "$line" || {
      rm -f "$body"
      echo "checksum-mismatch" >&2
      return 1
    }
    row_is_valid || {
      rm -f "$body"
      echo "checksum-mismatch" >&2
      return 1
    }
    if [ "$ROW_CATEGORY" != "$category" ]; then
      rm -f "$body"
      echo "checksum-mismatch" >&2
      return 1
    fi
    amount="$(amount_to_int "$ROW_AMOUNT")" || {
      rm -f "$body"
      echo "checksum-mismatch" >&2
      return 1
    }
    actual=$((actual + amount))
    count=$((count + 1))
    printf '%s\n' "$ROW_RAW" >> "$body"
  done < "$src"

  if [ "$actual" -ne "$expected" ]; then
    rm -f "$body"
    echo "checksum-mismatch" >&2
    return 1
  fi

  # the ledger is only touched once the file verified
  if [ "$count" -gt 0 ]; then
    store_prepare_append "$(store_path)"
    store_append_rows "$body"
  fi
  rm -f "$body"

  printf 'imported=%s\n' "$count"
  return 0
}
