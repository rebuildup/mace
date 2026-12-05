#!/usr/bin/env bash
# export.sh — handoff export helpers.

# export_ledger <dest>
# Writes the active ledger rows to <dest> with the same TSV layout as
# data/ledger.tsv (date, amount_cents, category, note), so the file can be
# handed to another project and read back with `ledger import`. Missing parent
# directories of <dest> are created. Exporting onto the active ledger file
# itself is refused: an export must never be able to truncate the ledger it
# reads from.
export_ledger() {
  local dest="$1"
  local file
  local dest_dir
  local dest_abs

  if [ -z "$dest" ]; then
    echo "export: destination file required" >&2
    return 2
  fi

  file="$(store_path)"
  dest_dir="$(dirname "$dest")"
  if ! mkdir -p "$dest_dir"; then
    echo "export: cannot create directory: $dest_dir" >&2
    return 1
  fi

  dest_abs="$(cd "$dest_dir" && pwd)/$(basename "$dest")"
  if [ "$dest_abs" = "$(store_abs_path)" ]; then
    echo "export: destination is the active ledger file: $dest" >&2
    return 2
  fi

  if [ -f "$file" ]; then
    if ! cat "$file" > "$dest"; then
      echo "export: cannot write: $dest" >&2
      return 1
    fi
  elif ! : > "$dest"; then
    echo "export: cannot write: $dest" >&2
    return 1
  fi
}
