#!/usr/bin/env bash
# transfer.sh — export and verified import of ledger rows.
#
# `ledger export` and `ledger import-check` form one pipeline: export writes
# the rows of one category together with a checksum of their amounts,
# import-check verifies that checksum before it appends the rows to the
# active ledger.

# transfer_awk_value <value>
# Prints <value> with every backslash doubled, so that awk's -v option does
# not read escape sequences in it.
transfer_awk_value() {
  printf '%s' "${1//\\/\\\\}"
}

# transfer_checksum <ledger> <category>
# Prints the sum of amount_cents over the rows of <ledger> whose category
# matches <category> exactly. Prints 0 when no row matches.
transfer_checksum() {
  local ledger="$1"
  local category="$2"

  if [ ! -f "$ledger" ]; then
    printf '0\n'
    return 0
  fi

  awk -F '\t' -v want="$(transfer_awk_value "$category")" '
    $3 == want { sum += $2 }
    END { printf "%d\n", sum + 0 }
  ' "$ledger"
}

# transfer_terminator <file>
# Prints the escape sequence of the line terminator <file> uses ("\r\n" for
# CRLF files, "\n" otherwise), so that it can be handed to awk -v.
transfer_terminator() {
  local file="$1"
  local first=""

  if [ -f "$file" ]; then
    IFS= read -r first < "$file" || true
  fi

  case "$first" in
    *$'\r') printf '\\r\\n' ;;
    *) printf '\\n' ;;
  esac
}

# transfer_rows <ledger> <category>
# Prints the rows of <ledger> whose category matches <category>, each with
# its original line terminator.
transfer_rows() {
  local ledger="$1"
  local category="$2"

  if [ ! -f "$ledger" ]; then
    return 0
  fi

  awk -F '\t' \
    -v want="$(transfer_awk_value "$category")" \
    -v ORS="$(transfer_terminator "$ledger")" '
      $3 == want { print $0 }
    ' "$ledger"
}

# transfer_same_path <path-a> <path-b>
# Succeeds when both paths name the same file.
transfer_same_path() {
  local a="$1"
  local b="$2"
  local dir_a dir_b

  dir_a="$(cd "$(dirname "$a")" 2>/dev/null && pwd -P)" || return 1
  dir_b="$(cd "$(dirname "$b")" 2>/dev/null && pwd -P)" || return 1
  [ "$dir_a" = "$dir_b" ] && [ "$(basename "$a")" = "$(basename "$b")" ]
}

# transfer_export <category> <outfile>
# Writes every row of the active ledger whose category matches <category> to
# <outfile>, preceded by exactly one header line:
#
#   # category=<category> checksum=<sum of amount_cents>
#
# The checksum is the sum of amount_cents over the exported rows, 0 when no
# row matches. The rows keep their original four tab separated fields and
# their original line terminator; the header always ends with "\n", so that
# the header pattern matches in every text tool. Missing parent directories
# of <outfile> are created.
transfer_export() {
  local category="$1"
  local outfile="$2"
  local ledger dir checksum

  ledger="$(store_path)"
  if transfer_same_path "$outfile" "$ledger"; then
    printf 'export: refusing to export onto the active ledger: %s\n' "$outfile" >&2
    return 2
  fi

  dir="$(dirname "$outfile")"
  if [ ! -d "$dir" ] && ! mkdir -p "$dir"; then
    printf 'export: cannot create directory: %s\n' "$dir" >&2
    return 1
  fi

  checksum="$(transfer_checksum "$ledger" "$category")"
  {
    printf '# category=%s checksum=%s\n' "$category" "$checksum"
    transfer_rows "$ledger" "$category"
  } > "$outfile"
}

# transfer_import <file>
# Reads a file produced by `ledger export`, verifies the checksum in its
# header against the amounts of the rows the file carries and, when the two
# agree, appends those rows to the active ledger. Prints "imported=<rows>"
# on success. A file that does not verify is reported as "checksum-mismatch"
# on stderr; the ledger is left untouched in that case.
transfer_import() {
  local file="$1"
  local header=""
  local expected=""
  local actual=""
  local ledger
  local line
  local count=0
  local re='^#[[:space:]]category=.*[[:space:]]checksum=(-?[0-9]+)$'

  if [ ! -f "$file" ]; then
    printf 'import-check: cannot read file: %s\n' "$file" >&2
    return 1
  fi

  IFS= read -r header < "$file" || header=""
  header="${header%$'\r'}"
  if [[ "$header" =~ $re ]]; then
    expected="${BASH_REMATCH[1]}"
  else
    printf 'checksum-mismatch\n' >&2
    return 1
  fi

  # the header is not a row: the amounts are the ones of the rows below it
  actual="$(awk -F '\t' 'NR > 1 { sum += $2 } END { printf "%d\n", sum + 0 }' "$file")"
  if [ "$expected" != "$actual" ]; then
    printf 'checksum-mismatch\n' >&2
    return 1
  fi

  ledger="$(store_path)"
  mkdir -p "$(dirname "$ledger")"
  # terminate the last row of the ledger before appending to it
  if [ -s "$ledger" ] && [ "$(tail -c 1 "$ledger" | wc -l)" -eq 0 ]; then
    printf '\n' >> "$ledger"
  fi

  {
    while IFS= read -r line || [ -n "$line" ]; do
      [ -n "$line" ] || continue
      printf '%s\n' "$line"
      count=$((count + 1))
    done < <(tail -n +2 "$file")
  } >> "$ledger"

  printf 'imported=%s\n' "$count"
}
