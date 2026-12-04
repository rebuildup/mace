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
# Appends the valid rows of the TSV file <src> to the active ledger and
# prints one summary line: "imported=<valid rows> skipped=<invalid rows>".
#
# A row is valid when it has exactly four tab-separated fields (date,
# amount_cents, category, note), a YYYY-MM-DD date, an integer amount_cents
# and a non-empty category and note. Invalid rows are skipped.
#
# A row that is already stored is not appended a second time, so re-delivering
# the same handoff file leaves the ledger unchanged while still reporting the
# rows as imported. A source file that cannot be read leaves the ledger
# untouched and fails with status 2.
store_import() {
  local src="$1"
  local file
  local tmpdir
  local valid=0
  local invalid=0
  local row
  local key

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "cannot read import file: $src" >&2
    return 2
  fi

  file="$(store_path)"
  if ! mkdir -p "$(dirname "$file")"; then
    echo "cannot create directory for ledger file: $file" >&2
    return 2
  fi
  [ -f "$file" ] || : > "$file"

  tmpdir="$(mktemp -d)"
  if ! row_filter "$src" "$tmpdir/valid.tsv" "$tmpdir/counts"; then
    rm -rf "$tmpdir"
    echo "cannot read import file: $src" >&2
    return 2
  fi
  if [ -r "$tmpdir/counts" ]; then
    read -r valid invalid < "$tmpdir/counts" || true
  fi
  case "$valid" in ''|*[!0-9]*) valid=0 ;; esac
  case "$invalid" in ''|*[!0-9]*) invalid=0 ;; esac

  # Snapshot of the rows already stored, with line terminators normalised, so
  # that a row delivered again with different line endings is still seen as a
  # duplicate.
  tr -d '\r' < "$file" > "$tmpdir/stored.tsv"

  while IFS= read -r row || [ -n "$row" ]; do
    [ -n "$row" ] || continue
    key="${row%$'\r'}"
    if ! grep -Fxq -- "$key" "$tmpdir/stored.tsv"; then
      store_append_row "$row" "$file"
      printf '%s\n' "$key" >> "$tmpdir/stored.tsv"
    fi
  done < "$tmpdir/valid.tsv"

  rm -rf "$tmpdir"

  printf 'imported=%d skipped=%d\n' "$valid" "$invalid"
}

# store_append_row <row> <file>
# Appends one TSV row to <file>. The previous last line is terminated first,
# so a ledger that does not end with a newline is not corrupted.
store_append_row() {
  local row="$1"
  local file="$2"

  if [ -s "$file" ] && [ -n "$(tail -c 1 "$file")" ]; then
    printf '\n' >> "$file"
  fi
  printf '%s\n' "$row" >> "$file"
}
