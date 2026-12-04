#!/usr/bin/env bash
# exchange.sh — helpers for the export / import-check pipeline.

# Field buffer filled by exchange_fields. Declared here so the variables are
# always defined, even before the first call.
EX_FIELDS=()
EX_FIELDS_COUNT=0

# exchange_fields <line>
# Splits a ledger row on tabs into EX_FIELDS and sets EX_FIELDS_COUNT to the
# number of fields found. The trailing field is kept verbatim, so a note that
# contains tabs survives an export/import round trip.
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
# True when the fields of the current row describe a complete ledger row
# (date, amount_cents, category, note).
exchange_row_ok() {
  [ "$EX_FIELDS_COUNT" -ge 4 ] || return 1
  [ -n "${EX_FIELDS[0]}" ] || return 1
  amount_is_valid "${EX_FIELDS[1]}" || return 1
  [ -n "${EX_FIELDS[2]}" ] || return 1
  [ -n "${EX_FIELDS[3]}" ] || return 1
  return 0
}

# exchange_select <file> <category>
# Prints every ledger row whose category matches <category> exactly, keeping
# the original fields. Rows that are not complete ledger rows are skipped.
# A trailing carriage return is dropped so the export is a plain LF text file.
exchange_select() {
  local file="$1"
  local category="$2"
  local line
  [ -f "$file" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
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
    exchange_fields "$line"
    amount="${EX_FIELDS[1]:-}"
    amount_is_valid "$amount" || continue
    sum=$((sum + amount))
  done
  printf '%s\n' "$sum"
}

# exchange_export <category> <outfile>
# Writes every ledger row in <category> to <outfile> as TSV, preceded by a
# single header line holding the category and the checksum of the exported
# rows. Parent directories of <outfile> are created when needed.
exchange_export() {
  local category="$1"
  local outfile="$2"
  local file
  local rows
  local sum=0
  file="$(store_path)"
  # The rows are read once so the checksum always describes the rows that
  # end up in the file.
  rows="$(exchange_select "$file" "$category")"
  if [ -n "$rows" ]; then
    sum="$(printf '%s\n' "$rows" | exchange_sum)"
  fi
  mkdir -p "$(dirname "$outfile")"
  {
    printf '# category=%s checksum=%s\n' "$category" "$sum"
    if [ -n "$rows" ]; then
      printf '%s\n' "$rows"
    fi
  } > "$outfile"
}

# exchange_import_check <file>
# Reads an export file, checks its header checksum against the amounts of the
# rows it carries and appends those rows to the active ledger. Prints
# "imported=<n>" on success. A bad checksum is reported as "checksum-mismatch"
# on stderr and leaves the ledger untouched.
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
  local row
  local raw
  local dest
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
    raw="$line"
    line="${raw%$'\r'}"
    if [ -z "$line" ]; then
      # a blank line carries no amount, so it cannot change the checksum
      continue
    fi
    exchange_fields "$line"
    if [ "$EX_FIELDS_COUNT" -lt 2 ]; then
      echo "checksum-mismatch" >&2
      return 1
    fi
    amount="${EX_FIELDS[1]:-}"
    if ! amount_is_valid "$amount"; then
      # an amount that is not a number can never add up to the checksum
      echo "checksum-mismatch" >&2
      return 1
    fi
    if ! exchange_row_ok; then
      echo "checksum-mismatch" >&2
      return 1
    fi
    if [ "${EX_FIELDS[2]}" != "$category" ]; then
      # a row from another category does not belong to this export
      echo "checksum-mismatch" >&2
      return 1
    fi
    sum=$((sum + amount))
    buffer[rows]="$raw"
    rows=$((rows + 1))
  done < "$src"

  if [ "$sum" -ne "$checksum" ]; then
    echo "checksum-mismatch" >&2
    return 1
  fi

  dest="$(store_path)"
  mkdir -p "$(dirname "$dest")"
  if [ "$rows" -gt 0 ]; then
    for row in "${buffer[@]}"; do
      printf '%s\n' "$row" >> "$dest"
    done
  fi
  printf 'imported=%s\n' "$rows"
}
