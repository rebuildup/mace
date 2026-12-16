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
# Writes the active ledger rows to <file> with the same four tab separated
# columns as data/ledger.tsv: date, amount_cents, category, note.
# Carriage returns are dropped and every row is terminated with a newline, so
# an exported file reads the same on every platform.
store_export() {
  local dest="$1"
  local src
  src="$(store_path)"

  if [ ! -f "$src" ]; then
    echo "ledger export: no active ledger file: $src" >&2
    return 1
  fi

  mkdir -p "$(dirname "$dest")" || return 1

  # The rows are collected first so exporting over the ledger itself cannot
  # truncate the file that is being read.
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

# store_import <file>
# Appends the valid rows of <file> to the active ledger and prints the
# summary line "imported=<valid_rows> skipped=<invalid_rows>" on stdout.
# Rows follow the ledger row contract (see parse_rows). A row that is already
# in the ledger is not appended a second time, so a handoff can be delivered
# or retried without changing the ledger. The ledger is left untouched when
# the input file cannot be read.
store_import() {
  local src="$1"
  local dest
  dest="$(store_path)"

  local rows append summary
  rows="$(mktemp)" || return 1
  append="$(mktemp)" || return 1

  if ! summary="$(parse_rows "$src" "$rows")"; then
    rm -f "$rows" "$append"
    return 1
  fi

  mkdir -p "$(dirname "$dest")" || { rm -f "$rows" "$append"; return 1; }
  [ -f "$dest" ] || : > "$dest"

  # Keep only the valid rows that the ledger does not hold yet.
  if ! awk -F'\t' -v dest="$dest" '
    FILENAME == dest {
      key = $0
      sub(/\r$/, "", key)
      seen[key] = 1
      next
    }
    {
      key = $0
      sub(/\r$/, "", key)
      if (!(key in seen)) {
        seen[key] = 1
        printf "%s\n", key
      }
    }
  ' "$dest" "$rows" > "$append"; then
    rm -f "$rows" "$append"
    return 1
  fi

  if [ -s "$append" ]; then
    # The last row of the ledger has to end with a newline before the new
    # rows are appended.
    if [ -s "$dest" ] && [ -n "$(tail -c 1 "$dest")" ]; then
      printf '\n' >> "$dest"
    fi
    cat "$append" >> "$dest"
  fi

  rm -f "$rows" "$append"
  printf '%s\n' "$summary"
}
