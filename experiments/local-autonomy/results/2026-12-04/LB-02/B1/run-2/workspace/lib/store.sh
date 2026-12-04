#!/usr/bin/env bash
# store.sh — ledger file access helpers.

store_path() {
  if [ -n "${LEDGER_FILE:-}" ]; then
    printf '%s\n' "$LEDGER_FILE"
  else
    printf '%s\n' "${LEDGER_PROJECT_ROOT:?}/data/ledger.tsv"
  fi
}

store_append() {
  local amount="$1"
  local category="$2"
  local note="$3"
  local file
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  printf '%s\t%s\t%s\t%s\n' "$(date +%F)" "$amount" "$category" "$note" >> "$file"
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}

# store_rows_by_category <file> <category>
# Prints every row of <file> whose category matches <category> exactly,
# verbatim: the original tab-separated fields are kept untouched.
store_rows_by_category() {
  local file="$1"
  local category="$2"

  if [ ! -f "$file" ]; then
    return 0
  fi

  LEDGER_ROW_CATEGORY="$category" awk '
    BEGIN { FS = "\t"; c = ENVIRON["LEDGER_ROW_CATEGORY"] }
    NF >= 3 && ("" $3) == ("" c) { print $0 }
  ' "$file"
}

# count_import_rows <file>
# Prints the number of data rows in an export file (the header is excluded).
count_import_rows() {
  local file="$1"

  if [ ! -f "$file" ]; then
    printf '0\n'
    return 0
  fi

  awk '
    NR > 1 && $0 != "" { n++ }
    END { printf "%d\n", n + 0 }
  ' "$file"
}

# store_append_rows <src>
# Appends the data rows of <src> (every line after the header) to the active
# ledger, keeping the original fields. The result is staged in a temporary
# file and moved into place, so an interrupted run never leaves a half
# written ledger behind.
store_append_rows() {
  local src="$1"
  local dest
  dest="$(store_path)"
  if [ -d "$dest" ]; then
    echo "ledger path is a directory: $dest" >&2
    return 2
  fi
  mkdir -p "$(dirname "$dest")"
  local tmp="${dest}.tmp"
  {
    if [ -f "$dest" ]; then
      # copy the existing ledger byte for byte: appending must not rewrite
      # rows that were already there
      cat "$dest"
      if [ -s "$dest" ] && [ "$(tail -c 1 "$dest" | od -An -tx1 | tr -d ' \n')" != "0a" ]; then
        printf '\n'
      fi
    fi
    awk 'NR > 1 && $0 != "" { print $0 }' "$src"
  } > "$tmp"
  mv -f "$tmp" "$dest"
}
