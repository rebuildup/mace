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
# Writes every row of the active ledger to <outfile> as tab-separated
# values, one row per line and without a header. A single trailing CR is
# dropped from every row so the result is plain LF text. The parent
# directory of <outfile> is created when missing. <outfile> is resolved
# against the current working directory.
store_export() {
  local outfile="$1"
  local file
  local dir
  local tmp
  file="$(store_path)"
  dir="$(dirname "$outfile")"
  mkdir -p "$dir"
  tmp="$(mktemp "$dir/.ledger-export.XXXXXX")" || return 1
  if [ -f "$file" ]; then
    if ! awk '{ sub(/\r$/, ""); if (length($0) > 0) print }' "$file" >"$tmp"; then
      rm -f "$tmp"
      return 1
    fi
  fi
  mv "$tmp" "$outfile"
}
