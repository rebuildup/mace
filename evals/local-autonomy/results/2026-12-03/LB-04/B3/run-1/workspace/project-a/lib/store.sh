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
# Writes every row of the active ledger to <dest> as TSV (no header), keeping
# the text of each row and its line terminator unchanged, so the exported file
# has the same format as the ledger file itself. The ledger is never modified.
# Prints the number of rows written.
store_export() {
  local dest="$1"
  local file
  local tmp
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

  # Written to a sibling file first so that exporting over the ledger itself
  # cannot truncate it.
  tmp="${dest}.tmp.$$"
  if [ -f "$file" ]; then
    cat -- "$file" > "$tmp" || { rm -f -- "$tmp"; echo "cannot write export file: $dest" >&2; return 2; }
  else
    : > "$tmp" || { rm -f -- "$tmp"; echo "cannot write export file: $dest" >&2; return 2; }
  fi
  mv -- "$tmp" "$dest" || { rm -f -- "$tmp"; echo "cannot write export file: $dest" >&2; return 2; }

  count="$(awk 'END { print NR + 0 }' "$dest")"
  printf '%s\n' "$count"
}
