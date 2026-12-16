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

# store_export <file>
# Writes the rows of the active ledger to <file> with the same four tab
# separated columns as data/ledger.tsv: date, amount_cents, category, note.
# Carriage returns are dropped and every row ends with a newline, so the
# exported file reads the same on every platform. The rows are collected
# before <file> is written, so exporting over the ledger itself cannot
# truncate the ledger that is being read.
store_export() {
  local dest="$1"
  local src
  src="$(store_path)"

  if [ ! -f "$src" ]; then
    echo "ledger export: no active ledger file: $src" >&2
    return 1
  fi

  mkdir -p "$(dirname "$dest")" || return 1

  local rows
  rows="$(mktemp)" || return 1
  if ! awk '{ sub(/\r$/, ""); printf "%s\n", $0 }' "$src" > "$rows"; then
    rm -f "$rows"
    return 1
  fi
  if ! cat "$rows" > "$dest"; then
    rm -f "$rows"
    return 1
  fi
  rm -f "$rows"
}
