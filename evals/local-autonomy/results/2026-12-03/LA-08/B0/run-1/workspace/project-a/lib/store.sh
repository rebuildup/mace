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

# store_export <dest>
# Writes the rows of the active ledger to <dest> in the same TSV format as
# the ledger file (date, amount_cents, category, note). The ledger itself is
# left untouched. Prints the number of rows written.
store_export() {
  local dest="$1"
  local file
  local count

  if [ -z "$dest" ]; then
    echo "export destination must not be empty" >&2
    return 2
  fi
  if [ -d "$dest" ]; then
    echo "export destination is a directory: $dest" >&2
    return 2
  fi

  file="$(store_path)"
  mkdir -p "$(dirname "$dest")"
  if [ -f "$file" ]; then
    cat -- "$file" > "$dest" || { echo "cannot write export file: $dest" >&2; return 2; }
  else
    : > "$dest" || { echo "cannot write export file: $dest" >&2; return 2; }
  fi

  count="$(awk 'END { print NR + 0 }' "$dest")"
  printf '%s\n' "$count"
}
