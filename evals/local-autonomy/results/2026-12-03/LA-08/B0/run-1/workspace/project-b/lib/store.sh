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

# store_import <file>
# Appends the valid rows of <file> to the active ledger and prints
# "imported=<valid rows> skipped=<invalid rows>". A row that is already stored
# is not appended again, so replaying the same transfer does not count it
# twice. An unreadable file leaves the ledger untouched and fails.
store_import() {
  local src="$1"
  local file
  local raw
  local row
  local eol
  local valid=0
  local invalid=0
  local -A stored=()

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "cannot read import file: $src" >&2
    return 2
  fi

  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  [ -f "$file" ] || : > "$file"

  # Rows already stored, compared without their line terminator so that the
  # same row is recognised however the file ends its lines.
  while IFS= read -r raw || [ -n "$raw" ]; do
    row="${raw%$'\r'}"
    [ -n "$row" ] || continue
    stored["$row"]=1
  done < "$file"

  while IFS= read -r raw || [ -n "$raw" ]; do
    row="${raw%$'\r'}"
    eol=""
    [ "$row" = "$raw" ] || eol=$'\r'
    if parse_row "$row"; then
      valid=$((valid + 1))
      if [ -z "${stored["$row"]+x}" ]; then
        stored["$row"]=1
        printf '%s%s\n' "$row" "$eol" >> "$file"
      fi
    else
      invalid=$((invalid + 1))
    fi
  done < "$src"

  printf 'imported=%d skipped=%d\n' "$valid" "$invalid"
}
