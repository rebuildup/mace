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

# store_export <outfile>
# Writes every ledger row to <outfile> as TSV (no header), one row per line.
# Missing parent directories of <outfile> are created. The write is atomic:
# rows go to a temporary file in the target directory that is renamed into
# place, so an interrupted export never leaves a half-written handoff file.
store_export() {
  local outfile="$1"
  local file
  file="$(store_path)"
  if [ ! -f "$file" ]; then
    echo "no ledger file to export: $file" >&2
    return 1
  fi

  local dir
  dir="$(dirname "$outfile")"
  mkdir -p "$dir"
  if [ -d "$outfile" ]; then
    echo "export target is a directory: $outfile" >&2
    return 1
  fi

  local tmp
  tmp="$(mktemp "$dir/.ledger-export.XXXXXX")"
  store_export_tmp="$tmp"
  trap 'rm -f "$store_export_tmp"' EXIT

  local line
  while IFS= read -r line || [ -n "$line" ]; do
    printf '%s\n' "${line%$'\r'}" >> "$tmp"
  done < "$file"

  mv -f "$tmp" "$outfile"
}
