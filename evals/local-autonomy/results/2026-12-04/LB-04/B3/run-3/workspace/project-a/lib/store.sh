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
# Writes every ledger row to <outfile> as tab-separated values, one row per
# line and without a header. The ledger itself is left untouched and missing
# parent directories of <outfile> are created. Prints the number of rows
# written.
store_export() {
  local outfile="$1"
  local file
  local raw
  local count=0

  file="$(store_path)"
  mkdir -p "$(dirname "$outfile")"

  if [ ! -f "$file" ]; then
    : > "$outfile"
    printf '0\n'
    return 0
  fi

  while IFS= read -r raw || [ -n "$raw" ]; do
    [ -n "$raw" ] || continue
    printf '%s\n' "$raw"
    count=$((count + 1))
  done < "$file" > "$outfile"

  printf '%s\n' "$count"
}
