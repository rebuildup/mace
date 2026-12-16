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
# Writes every ledger row to <outfile> as TSV, without a header row. The
# outfile path is resolved against the current working directory, so a
# relative path lands where the caller expects it. Rows are copied verbatim
# (a trailing carriage return is kept), so an export round-trips through
# `ledger import` unchanged. Returns non-zero when the target cannot be
# written.
store_export() {
  local outfile="$1"
  local file
  local dir
  local tmp
  local line

  if [ -d "$outfile" ]; then
    echo "export target is a directory: $outfile" >&2
    return 1
  fi

  file="$(store_path)"
  dir="$(dirname "$outfile")"
  mkdir -p "$dir" || return 1

  # Write to a temporary file next to the target and move it into place, so a
  # half-written export is never visible to the next reader.
  tmp="$(mktemp "$dir/.ledger-export.XXXXXX")" || return 1
  if [ -f "$file" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      printf '%s\n' "$line"
    done < "$file" > "$tmp"
  else
    : > "$tmp"
  fi

  mv -f "$tmp" "$outfile" || { rm -f "$tmp"; return 1; }
}
