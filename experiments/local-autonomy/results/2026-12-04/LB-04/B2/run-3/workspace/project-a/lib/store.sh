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
# Writes every ledger row to <file> as TSV, one row per line and without a
# header line, and prints the number of rows written.
#
# The ledger itself is never modified: the rows are copied into a temporary
# file next to the target and that file is then moved into place, so a
# half-written export can never corrupt the ledger and an export over the
# ledger path is refused.
store_export() {
  local out="$1"
  local ledger
  local tmp
  local count

  ledger="$(store_path)"

  if [ -z "$out" ]; then
    echo "export needs a target file" >&2
    return 2
  fi
  if [ -d "$out" ]; then
    echo "export target is a directory: $out" >&2
    return 2
  fi
  if [ "$out" = "$ledger" ] || { [ -e "$out" ] && [ "$out" -ef "$ledger" ]; }; then
    echo "refusing to export over the ledger: $ledger" >&2
    return 2
  fi

  if ! mkdir -p "$(dirname "$out")"; then
    echo "cannot create export directory: $(dirname "$out")" >&2
    return 2
  fi

  if ! tmp="$(mktemp "$out.XXXXXX" 2>/dev/null)"; then
    echo "cannot create temporary export file next to: $out" >&2
    return 1
  fi

  if [ -f "$ledger" ]; then
    if ! cat "$ledger" > "$tmp"; then
      rm -f "$tmp"
      echo "cannot read ledger: $ledger" >&2
      return 1
    fi
  fi

  count="$(awk 'END { print NR }' "$tmp")"

  if ! mv "$tmp" "$out"; then
    rm -f "$tmp"
    echo "cannot write export file: $out" >&2
    return 1
  fi

  printf '%s\n' "$count"
}
