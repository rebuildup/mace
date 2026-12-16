#!/usr/bin/env bash
# exchange.sh — helpers for the export / import-check pipeline.
#
# An export file is a TSV file made of exactly one header line
#
#   # category=<category> checksum=<N>
#
# followed by the exported rows, one per line. <N> is the sum of amount_cents
# over the exported rows (0 when no row matches the category).
#
# `ledger export` writes such a file, `ledger import-check` reads it back,
# verifies the checksum in the header against the amounts of the rows it
# carries and only then appends those rows to the active ledger.

# Fields of the row that is currently being inspected. Filled in by
# exchange_fields. Declared here so the array always exists.
EX_FIELDS=()
EX_FIELDS_COUNT=0

# exchange_fields <line>
# Splits a ledger row on tabs into EX_FIELDS and sets EX_FIELDS_COUNT to the
# number of fields found. A note that contains tabs therefore produces more
# than four fields; callers keep the row itself verbatim, so such a note
# survives an export/import round trip.
exchange_fields() {
  local rest="$1"
  local count=0
  EX_FIELDS=()
  while [ "$rest" != "${rest#*$'\t'}" ]; do
    EX_FIELDS[count]="${rest%%$'\t'*}"
    count=$((count + 1))
    rest="${rest#*$'\t'}"
  done
  EX_FIELDS[count]="$rest"
  EX_FIELDS_COUNT=$((count + 1))
}

# exchange_row_ok
# True when the current row is a complete ledger row: a date, an integer
# amount_cents, a category and a note.
exchange_row_ok() {
  [ "$EX_FIELDS_COUNT" -ge 4 ] || return 1
  [ -n "${EX_FIELDS[0]}" ] || return 1
  amount_is_valid "${EX_FIELDS[1]}" || return 1
  [ -n "${EX_FIELDS[2]}" ] || return 1
  [ -n "${EX_FIELDS[3]}" ] || return 1
  return 0
}

# exchange_select <file> <category>
# Prints every ledger row of <file> whose category matches <category> exactly,
# one row per line. Rows that are not complete ledger rows are skipped and a
# trailing carriage return is dropped, so an export is a plain LF text file
# even when the ledger uses CRLF line endings.
exchange_select() {
  local file="$1"
  local category="$2"
  local line

  [ -f "$file" ] || return 0

  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    [ -n "$line" ] || continue
    exchange_fields "$line"
    exchange_row_ok || continue
    [ "${EX_FIELDS[2]}" = "$category" ] || continue
    printf '%s\n' "$line"
  done < "$file"
}

# exchange_sum
# Reads ledger rows on stdin and prints the sum of their amount_cents.
exchange_sum() {
  local line
  local amount
  local sum=0

  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    [ -n "$line" ] || continue
    exchange_fields "$line"
    amount="${EX_FIELDS[1]:-}"
    amount_is_valid "$amount" || continue
    sum=$((sum + amount))
  done

  printf '%s\n' "$sum"
}

# exchange_abs_path <path>
# Prints the absolute form of <path>. The parent directory does not have to
# exist; the path is then resolved against the current directory as far as
# that is possible.
exchange_abs_path() {
  local path="$1"
  local dir
  local base

  dir="$(dirname "$path")"
  base="$(basename "$path")"
  if [ -d "$dir" ]; then
    dir="$(cd "$dir" && pwd -P)"
  fi
  printf '%s/%s\n' "$dir" "$base"
}

# exchange_is_ledger <path>
# True when <path> points at the active ledger file.
exchange_is_ledger() {
  local path="$1"
  local ledger

  ledger="$(store_path)"
  [ "$(exchange_abs_path "$path")" = "$(exchange_abs_path "$ledger")" ]
}

# exchange_export <category> <outfile>
# Writes every ledger row of <category> to <outfile> as TSV, preceded by
# exactly one header line holding the category and the checksum of the
# exported rows. Missing parent directories are created and the file is
# written through a temporary file in the target directory, so a half written
# export is never visible under <outfile>.
exchange_export() {
  local category="$1"
  local outfile="$2"
  local file
  local dir
  local tmp
  local rows
  local sum=0

  file="$(store_path)"
  dir="$(dirname "$outfile")"
  if ! mkdir -p "$dir"; then
    echo "cannot create directory: $dir" >&2
    return 1
  fi

  if ! tmp="$(mktemp "$dir/.ledger-export.XXXXXX")"; then
    echo "cannot create a temporary file in: $dir" >&2
    return 1
  fi

  # The rows are read once, so the checksum always describes the rows that
  # end up in the file.
  rows="$(exchange_select "$file" "$category")"
  if [ -n "$rows" ]; then
    sum="$(printf '%s\n' "$rows" | exchange_sum)"
  fi

  {
    printf '# category=%s checksum=%s\n' "$category" "$sum"
    if [ -n "$rows" ]; then
      printf '%s\n' "$rows"
    fi
  } > "$tmp" || { rm -f "$tmp"; return 1; }

  if ! mv -f "$tmp" "$outfile"; then
    rm -f "$tmp"
    return 1
  fi
}

# exchange_import_check <file>
# Reads an export file, checks the checksum of its header against the amounts
# of the rows it carries and, when the two agree, appends those rows to the
# active ledger. Prints "imported=<n>" on success.
#
# A file that does not add up is reported as "checksum-mismatch" on stderr and
# exits with 1; the ledger is left untouched in that case.
exchange_import_check() {
  local src="$1"
  local header=''
  local rest
  local category
  local checksum
  local line
  local first=1
  local amount
  local sum=0
  local rows=0
  local dest
  local dir
  local staged
  local row
  local -a buffer=()

  if [ ! -f "$src" ]; then
    echo "no-such-file: $src" >&2
    return 1
  fi

  # The header carries the category and the checksum of the exported rows. A
  # file without a usable header cannot be verified, so it is rejected with
  # the same message as a checksum that does not add up.
  IFS= read -r header < "$src" || true
  header="${header%$'\r'}"
  case "$header" in
    '# category='*' checksum='*) ;;
    *)
      echo "checksum-mismatch" >&2
      return 1
      ;;
  esac
  rest="${header#\# category=}"
  category="${rest%% checksum=*}"
  checksum="${rest##* checksum=}"
  if ! amount_is_valid "$checksum"; then
    echo "checksum-mismatch" >&2
    return 1
  fi

  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$first" -eq 1 ]; then
      first=0
      continue
    fi
    line="${line%$'\r'}"
    [ -n "$line" ] || continue
    exchange_fields "$line"
    if ! exchange_row_ok; then
      echo "checksum-mismatch" >&2
      return 1
    fi
    amount="${EX_FIELDS[1]}"
    if [ "${EX_FIELDS[2]}" != "$category" ]; then
      # a row of another category does not belong to this export
      echo "checksum-mismatch" >&2
      return 1
    fi
    sum=$((sum + amount))
    buffer[rows]="$line"
    rows=$((rows + 1))
  done < "$src"

  if [ "$sum" -ne "$checksum" ]; then
    echo "checksum-mismatch" >&2
    return 1
  fi

  if [ "$rows" -gt 0 ]; then
    dest="$(store_path)"
    dir="$(dirname "$dest")"
    if ! mkdir -p "$dir"; then
      echo "cannot create directory: $dir" >&2
      return 1
    fi
    if ! staged="$(mktemp "$dir/.ledger-import.XXXXXX" 2>/dev/null)"; then
      if ! staged="$(mktemp "${TMPDIR:-/tmp}/ledger-import.XXXXXX" 2>/dev/null)"; then
        echo "cannot create a temporary file for the import" >&2
        return 1
      fi
    fi
    for row in "${buffer[@]}"; do
      printf '%s\n' "$row" >> "$staged"
    done
    # A ledger that does not end in a newline gets one before the first
    # imported row, so the imported rows stay complete rows.
    if [ -s "$dest" ] && [ "$(tail -c 1 "$dest" | wc -l)" -eq 0 ]; then
      printf '\n' >> "$dest"
    fi
    if ! cat "$staged" >> "$dest"; then
      rm -f "$staged"
      return 1
    fi
    rm -f "$staged"
  fi

  printf 'imported=%s\n' "$rows"
}
