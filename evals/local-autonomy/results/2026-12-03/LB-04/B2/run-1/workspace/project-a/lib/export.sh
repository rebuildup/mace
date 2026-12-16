#!/usr/bin/env bash
# export.sh - handoff export helpers.
#
# The export writes the rows of the active ledger to a file that another
# project can read back with `ledger import`: the same TSV layout as
# data/ledger.tsv (date, amount_cents, category, note), one row per line and
# without a header line.

# export_ledger <dest>
# Writes every row of the active ledger to <dest>.  The destination is
# written through a temporary file in the destination directory and moved
# into place, so an interrupted export never leaves a half written handover
# file behind.  Exporting onto the active ledger itself is refused: an
# export must never be able to truncate the ledger it reads from.
export_ledger() {
  local dest="${1:-}"
  local file
  local dest_dir
  local tmp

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

  if [ "$(cd "$dest_dir" && pwd)/$(basename "$dest")" = "$(store_abs_path)" ]; then
    echo "export: destination is the active ledger file: $dest" >&2
    return 2
  fi

  tmp="$(mktemp "$dest_dir/.ledger-export.XXXXXX")" || {
    echo "export: cannot create a temporary file in: $dest_dir" >&2
    return 1
  }

  if [ -f "$file" ]; then
    if ! cat "$file" > "$tmp"; then
      rm -f "$tmp"
      echo "export: cannot read the ledger: $file" >&2
      return 1
    fi
  elif ! : > "$tmp"; then
    rm -f "$tmp"
    echo "export: cannot write: $dest" >&2
    return 1
  fi

  chmod 0644 "$tmp" 2>/dev/null || true
  if ! mv -f "$tmp" "$dest"; then
    rm -f "$tmp"
    echo "export: cannot write: $dest" >&2
    return 1
  fi
}
