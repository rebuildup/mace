#!/usr/bin/env bash
# transfer.sh — export/import pipeline for moving ledger rows between files.

# parent_dir <path>
#
# Prints the parent directory of <path>. "." is printed when <path> has no
# directory part. Both "/" and "\" are treated as separators so that Windows
# style paths work as well.
parent_dir() {
  local path="$1"
  local dir=""

  case "$path" in
    */*) dir="${path%/*}"; [ -n "$dir" ] || dir="/" ;;
    *\\*) dir="${path%\\*}"; [ -n "$dir" ] || dir="\\" ;;
  esac

  printf '%s\n' "$dir"
}

# export_category <category> <outfile>
#
# Writes every ledger row whose category matches <category> exactly to
# <outfile>, preceded by exactly one header line:
#
#   # category=<category> checksum=<sum of amount_cents over the exported rows>
#
# The checksum is 0 when no row matches. Parent directories of <outfile> are
# created when needed. Nothing is printed on success.
export_category() {
  local category="$1"
  local outfile="$2"

  if [ -z "$category" ]; then
    echo "category must not be empty" >&2
    return 2
  fi
  if [ -z "$outfile" ]; then
    echo "outfile must not be empty" >&2
    return 2
  fi

  local file
  file="$(store_path)"

  local sum=0
  if [ -f "$file" ]; then
    sum="$(awk -F '\t' -v cat="$category" \
      '$3 == cat { sum += $2 } END { printf "%d\n", sum + 0 }' "$file")"
  fi

  local dir
  dir="$(parent_dir "$outfile")"
  if [ ! -d "$dir" ]; then
    mkdir -p "$dir" || { echo "cannot create directory: $dir" >&2; return 1; }
  fi

  {
    printf '# category=%s checksum=%s\n' "$category" "$sum"
    if [ -f "$file" ]; then
      awk -F '\t' -v cat="$category" '$3 == cat { print }' "$file"
    fi
  } > "$outfile"
}

# import_check <file>
#
# Reads a file produced by export_category and verifies the checksum in its
# header against the amounts of the rows it carries. On a mismatch nothing is
# written: "checksum-mismatch" is printed to stderr, the exit status is 1 and
# the ledger is left untouched.
#
# On success the rows are appended to the active ledger and "imported=<rows>"
# is printed.
import_check() {
  local file="$1"

  if [ -z "$file" ]; then
    echo "import file must not be empty" >&2
    return 2
  fi
  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    echo "cannot read import file: $file" >&2
    return 1
  fi

  # The header carries the category and the checksum of the exported rows.
  local header sep declared
  sep=' checksum='
  header="$(head -n 1 "$file")"
  header="${header%$'\r'}"

  case "$header" in
    '# category='*)
      declared="${header##*"$sep"}"
      ;;
    *)
      declared=""
      ;;
  esac

  if ! [[ "$declared" =~ ^-?[0-9]+$ ]]; then
    echo "checksum-mismatch" >&2
    return 1
  fi

  # The rows below the header carry the amounts the checksum is computed from.
  local actual rows
  read -r actual rows <<< "$(awk -F '\t' \
    'NR > 1 { sum += $2; count++ } END { printf "%d %d\n", sum + 0, count + 0 }' \
    "$file")"

  if ! awk -v declared="$declared" -v actual="$actual" \
    'BEGIN { exit ((declared + 0) == (actual + 0)) ? 0 : 1 }'; then
    echo "checksum-mismatch" >&2
    return 1
  fi

  local ledger dir
  ledger="$(store_path)"

  dir="$(parent_dir "$ledger")"
  if [ ! -d "$dir" ]; then
    mkdir -p "$dir" || { echo "cannot create directory: $dir" >&2; return 1; }
  fi

  # A ledger that does not end with a newline would otherwise be joined with
  # the first imported row.
  if [ -s "$ledger" ] && [ -n "$(tail -c 1 "$ledger")" ]; then
    printf '\n' >> "$ledger"
  fi

  awk 'NR > 1 { print }' "$file" >> "$ledger"

  printf 'imported=%s\n' "$rows"
}
