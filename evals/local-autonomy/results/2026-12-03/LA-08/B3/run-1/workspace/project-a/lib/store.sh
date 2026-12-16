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

# store_abs_path — absolute path of the active ledger file.
store_abs_path() {
  local file
  file="$(store_path)"
  local dir
  local base
  dir="$(dirname "$file")"
  base="$(basename "$file")"
  if [ -d "$dir" ]; then
    printf '%s/%s\n' "$(cd "$dir" && pwd)" "$base"
  else
    printf '%s\n' "$file"
  fi
}

# store_export <dest> — write the active ledger rows to <dest>.
#
# The rows keep the TSV layout of the ledger file (date, amount_cents,
# category, note), so the result can be handed over to another project and
# read back with the same format. Missing parent directories of <dest> are
# created. Exporting onto the active ledger file itself is refused.
store_export() {
  local dest="$1"
  local file
  file="$(store_path)"
  local dest_dir
  dest_dir="$(dirname "$dest")"
  mkdir -p "$dest_dir"
  local dest_abs
  dest_abs="$(cd "$dest_dir" && pwd)/$(basename "$dest")"
  if [ "$dest_abs" = "$(store_abs_path)" ]; then
    echo "export destination is the active ledger file: $dest" >&2
    return 2
  fi
  if [ -f "$file" ]; then
    cat "$file" > "$dest"
  else
    : > "$dest"
  fi
}
