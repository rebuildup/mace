#!/usr/bin/env bash
# export.sh — handoff export helpers.

# export_abs_path <path>
# Prints the absolute path of <path>. The path does not have to exist: the
# parent directory is resolved, the last segment is appended as it is.
export_abs_path() {
  local target="$1"
  local dir
  local base
  dir="$(dirname "$target")"
  base="$(basename "$target")"
  if [ -d "$dir" ]; then
    printf '%s/%s\n' "$(cd "$dir" && pwd)" "$base"
  else
    printf '%s\n' "$target"
  fi
}

# export_ledger <dest>
# Writes the rows of the active ledger to <dest> with the same TSV layout
# as data/ledger.tsv (date, amount_cents, category, note) and no header row,
# so the file can be handed to another project and read back with
# `ledger import`. Missing parent directories of <dest> are created.
#
# The source ledger is never modified: its rows are copied through a
# temporary file, so an export can never truncate the ledger it reads from.
# Exporting onto the active ledger itself is refused for the same reason.
export_ledger() {
  local dest="${1-}"
  local src
  local dest_dir
  local staged

  if [ -z "$dest" ]; then
    echo "export: destination file required" >&2
    return 2
  fi

  src="$(store_path)"
  if [ ! -f "$src" ]; then
    echo "export: no ledger to export: $src" >&2
    return 1
  fi

  dest_dir="$(dirname "$dest")"
  if ! mkdir -p "$dest_dir"; then
    echo "export: cannot create directory: $dest_dir" >&2
    return 1
  fi

  if [ "$(export_abs_path "$dest")" = "$(export_abs_path "$src")" ]; then
    echo "export: destination is the active ledger file: $dest" >&2
    return 2
  fi

  staged="$(mktemp "${TMPDIR:-/tmp}/ledger-export.XXXXXXXX" 2>/dev/null || true)"
  if [ -z "$staged" ]; then
    echo "export: cannot create temporary file" >&2
    return 1
  fi

  if ! cat "$src" > "$staged"; then
    rm -f "$staged"
    echo "export: cannot read ledger: $src" >&2
    return 1
  fi

  if ! cat "$staged" > "$dest"; then
    rm -f "$staged"
    echo "export: cannot write: $dest" >&2
    return 1
  fi

  rm -f "$staged"
  return 0
}
