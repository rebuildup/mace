#!/usr/bin/env bash
# export.sh — handoff export helpers.
#
# export_ledger <file>
# Writes the active ledger rows to <file> in the same TSV format as
# data/ledger.tsv (date, amount_cents, category, note; tab separated).
#
# The active ledger is only read, never modified, so the exporting marker keeps
# ownership of its own data and the receiving marker can never change it by
# accident. The destination is written through a temporary file in the
# destination directory and moved into place, so an interrupted export never
# leaves a half written transfer artifact behind.
#
# The destination path is resolved against the working directory of the caller
# and its parent directory is created when it does not exist yet.

export_ledger() {
  local dest="$1"
  local src
  local dir
  local tmp

  if [ -z "$dest" ]; then
    echo "export: destination file required" >&2
    return 2
  fi
  if [ -d "$dest" ]; then
    echo "export: destination is a directory: $dest" >&2
    return 2
  fi

  src="$(store_path)"
  dir="$(dirname "$dest")"

  if ! mkdir -p "$dir"; then
    echo "export: cannot create directory: $dir" >&2
    return 1
  fi

  if ! tmp="$(mktemp "$dir/.export.XXXXXX")"; then
    echo "export: cannot create temporary file in: $dir" >&2
    return 1
  fi

  # A missing ledger means an empty ledger, not an error: the destination is
  # still created so the receiving marker always has an artifact to read.
  if [ -f "$src" ]; then
    if ! cat "$src" > "$tmp"; then
      rm -f "$tmp"
      echo "export: cannot read ledger: $src" >&2
      return 1
    fi
  fi

  if ! mv "$tmp" "$dest"; then
    rm -f "$tmp"
    echo "export: cannot write: $dest" >&2
    return 1
  fi
}
