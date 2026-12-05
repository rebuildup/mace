#!/usr/bin/env bash
# transfer.sh — export / import-check helpers for the ledger transfer pipeline.
#
# Layout of an export file (TSV):
#   # category=<category> checksum=<N>
#   <date>\t<amount_cents>\t<category>\t<note>
#   ...
#
# The header carries the sum of amount_cents over the exported rows, so the
# receiver can detect a tampered file before touching the ledger.

# transfer_checksum <file> <category>
# Prints the sum of amount_cents over the rows of <file> whose category
# matches <category> exactly. Always prints a number (0 when nothing
# matches) and always succeeds: unlike calc.sh's sum_file, an empty result
# is not an error here.
transfer_checksum() {
  local file="$1"
  local category="$2"
  local sum

  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    printf '0\n'
    return 0
  fi

  # ENVIRON keeps the category byte-exact (no -v escape processing) and the
  # `""` concatenation forces a string comparison, so "01" never matches "1".
  sum="$(TRANSFER_CATEGORY="$category" awk -F '\t' '
    ($3 "") == (ENVIRON["TRANSFER_CATEGORY"] "") { sum += $2 }
    END { printf "%d\n", sum + 0 }
  ' "$file")" || sum=""

  printf '%s\n' "${sum:-0}"
}

# transfer_rows <file> <category>
# Prints the matching rows of <file> verbatim (original tab-separated fields).
transfer_rows() {
  local file="$1"
  local category="$2"

  [ -f "$file" ] || return 0

  TRANSFER_CATEGORY="$category" awk -F '\t' '
    ($3 "") == (ENVIRON["TRANSFER_CATEGORY"] "") { print $0 }
  ' "$file"
}

# transfer_header_checksum <file>
# Prints the checksum advertised in the header of an export file. Returns 1
# when the file has no valid header (R13: never treat that as "checksum 0").
transfer_header_checksum() {
  local file="$1"
  local header
  local re

  header="$(head -n 1 "$file")"
  re='^# category=(.+) checksum=(-?[0-9]+)$'
  if [[ "$header" =~ $re ]]; then
    printf '%s\n' "${BASH_REMATCH[2]}"
    return 0
  fi
  return 1
}

# transfer_file_checksum <file>
# Prints the sum of amount_cents over the data rows of an export file (the
# header line is ignored). Non-numeric amounts count as 0.
transfer_file_checksum() {
  local file="$1"
  local sum

  sum="$(awk -F '\t' '
    NR > 1 { sum += $2 }
    END { printf "%d\n", sum + 0 }
  ' "$file")" || sum=""

  printf '%s\n' "${sum:-0}"
}

# transfer_file_count <file>
# Prints the number of data rows (non-empty lines after the header).
transfer_file_count() {
  local file="$1"
  local count

  count="$(awk '
    NR > 1 && length($0) > 0 { n++ }
    END { printf "%d\n", n + 0 }
  ' "$file")" || count=""

  printf '%s\n' "${count:-0}"
}

# transfer_file_rows <file>
# Prints the data rows of an export file verbatim (header skipped).
transfer_file_rows() {
  local file="$1"

  awk '
    NR > 1 && length($0) > 0 { print $0 }
  ' "$file"
}

# transfer_append_rows <src> <dst>
# Appends the data rows of <src> to <dst>, verbatim. Creates the parent
# directory and the file when missing.
transfer_append_rows() {
  local src="$1"
  local dst="$2"

  mkdir -p "$(dirname "$dst")"

  # Keep the appended rows on their own lines when the ledger does not end
  # with a newline yet.
  if [ -s "$dst" ] && [ -n "$(tail -c 1 "$dst")" ]; then
    printf '\n' >> "$dst"
  fi

  transfer_file_rows "$src" >> "$dst"
}
