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

# store_import <src>
# Appends the valid rows of <src> to the active ledger and prints
# "imported=<valid rows> skipped=<invalid rows>".
#
# A row is valid when it has exactly four tab-separated fields (date,
# amount_cents, category, note), a YYYY-MM-DD date, an integer amount_cents
# and a non-empty category and note.
#
# A row that is already stored is not appended a second time, so replaying the
# same transfer leaves the ledger unchanged and still reports the rows as
# imported. An unreadable source file leaves the ledger untouched and fails.
store_import() {
  local src="$1"
  local file
  local raw
  local row
  local imported=0
  local skipped=0
  local stored

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "cannot read import file: $src" >&2
    return 2
  fi

  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  [ -f "$file" ] || : > "$file"

  # Rows already stored, keyed without their line terminator so that a row is
  # recognised however the file ends its lines.
  stored=$'\n'
  while IFS= read -r raw || [ -n "$raw" ]; do
    row="${raw%$'\r'}"
    stored+="$row"$'\n'
  done < "$file"

  while IFS= read -r raw || [ -n "$raw" ]; do
    row="${raw%$'\r'}"
    if ! parse_row "$row"; then
      skipped=$((skipped + 1))
      continue
    fi
    imported=$((imported + 1))
    if [[ "$stored" != *$'\n'"$row"$'\n'* ]]; then
      stored+="$row"$'\n'
      if [ "$row" = "$raw" ]; then
        printf '%s\n' "$row" >> "$file"
      else
        printf '%s\r\n' "$row" >> "$file"
      fi
    fi
  done < "$src"

  printf 'imported=%d skipped=%d\n' "$imported" "$skipped"
}
