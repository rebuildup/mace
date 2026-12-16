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

# abs_path <path>
# Prints <path> as an absolute path. Returns 1 when the parent directory of
# the path does not exist.
abs_path() {
  local path="$1"
  local dir
  local base
  dir="$(dirname "$path")"
  [ -d "$dir" ] || return 1
  dir="$(cd "$dir" && pwd)" || return 1
  base="$(basename "$path")"
  printf '%s/%s\n' "$dir" "$base"
}

# store_export <target>
# Writes the rows of the active ledger to <target> using the same TSV format
# as data/ledger.tsv (date, amount_cents, category, note). The rows are copied
# unchanged: no header line is added and no trailing blank line is written.
# The target path is resolved against the current working directory.
store_export() {
  local target="$1"
  local dir
  local base
  local ledger
  local ledger_abs
  local tmp
  local rows

  ledger="$(store_path)"
  ledger_abs="$(abs_path "$ledger")" || ledger_abs="$ledger"

  dir="$(dirname "$target")"
  if ! mkdir -p "$dir" 2>/dev/null; then
    echo "export: cannot create directory: $dir" >&2
    return 2
  fi
  if ! dir="$(cd "$dir" && pwd)"; then
    echo "export: cannot resolve directory: $dir" >&2
    return 2
  fi
  base="$(basename "$target")"
  target="$dir/$base"

  if [ "$target" = "$ledger_abs" ]; then
    echo "export: refusing to overwrite the active ledger: $ledger" >&2
    return 2
  fi

  if ! tmp="$(mktemp "$dir/.export.XXXXXX")"; then
    echo "export: cannot create a temporary file in: $dir" >&2
    return 2
  fi

  rows=0
  if [ -f "$ledger" ]; then
    if ! cat -- "$ledger" > "$tmp"; then
      rm -f "$tmp"
      echo "export: cannot read the active ledger: $ledger" >&2
      return 2
    fi
    rows="$(awk 'END { print NR + 0 }' "$ledger")"
  fi

  if ! mv -f "$tmp" "$target"; then
    rm -f "$tmp"
    echo "export: cannot write to: $target" >&2
    return 2
  fi

  echo "export: wrote $rows row(s) to $target" >&2
}
