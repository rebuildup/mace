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
# Writes every ledger row to <outfile> as TSV, without a header row, and
# prints "exported=<rows>".
#
# The path is used as given and is therefore resolved against the current
# working directory. Missing parent directories are created. The rows are
# staged in a temporary file next to the target and moved into place, so a
# half written export is never visible to the receiver of the handoff. The
# ledger itself is only read, never modified.
store_export() {
  local outfile="$1"
  local file
  local rows
  local tmp

  file="$(store_path)"
  if ! mkdir -p "$(dirname "$outfile")"; then
    echo "cannot create directory for export file: $outfile" >&2
    return 2
  fi

  tmp="${outfile}.tmp.$$"
  if [ -f "$file" ]; then
    if ! cat "$file" > "$tmp"; then
      rm -f "$tmp"
      echo "cannot read ledger file: $file" >&2
      return 2
    fi
  else
    : > "$tmp"
  fi
  rows="$(awk 'END { print NR + 0 }' "$tmp")"

  if ! mv "$tmp" "$outfile"; then
    rm -f "$tmp"
    return 2
  fi

  printf 'exported=%d\n' "$rows"
}
