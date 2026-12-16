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
# Appends the valid rows of <file> to the active ledger and prints the
# summary line "imported=<valid_rows> skipped=<invalid_rows>" on stdout.
# The rows have to follow the ledger row contract (see parse_rows). A row
# the ledger already holds is not appended a second time, so a handoff that
# is delivered or retried does not change the ledger twice. The ledger is
# left untouched when <file> cannot be read.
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

  # Keep the valid rows the ledger does not hold yet.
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
