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
# Reads a TSV file with the same four columns as data/ledger.tsv (date,
# amount_cents, category, note) and appends the valid rows to the active
# ledger. Exactly one summary line is printed:
#
#   imported=<valid row count> skipped=<invalid row count>
#
# A row is valid only when it has exactly four tab separated fields, the date
# matches YYYY-MM-DD, amount_cents is an integer and category and note are
# non-empty. Invalid rows are skipped. The rows are buffered first, so a file
# that cannot be read leaves the ledger unchanged.
store_import() {
  local src="$1"
  local ledger
  local tmpdir
  local valid
  local line
  local eol
  local tabs
  local fields
  local sentinel
  local date
  local amount
  local category
  local note
  local imported=0
  local skipped=0

  if [ -z "$src" ]; then
    echo "import: source file required" >&2
    return 2
  fi
  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "import: cannot read file: $src" >&2
    return 2
  fi

  ledger="$(store_path)"

  if ! tmpdir="$(mktemp -d)"; then
    echo "import: cannot create a temporary directory" >&2
    return 2
  fi
  valid="$tmpdir/valid.tsv"
  : > "$valid"

  while IFS= read -r line || [ -n "$line" ]; do
    # Accept CRLF input as well as LF input and keep the line ending of the
    # source row for the row that is written to the ledger.
    eol=""
    case "$line" in
      *$'\r') eol=$'\r'; line="${line%$'\r'}" ;;
    esac

    # A valid row has exactly three tabs, so four fields.
    tabs="${line//[!$'\t']/}"
    fields=$(( ${#tabs} + 1 ))
    if [ "$fields" -ne 4 ]; then
      skipped=$((skipped + 1))
      continue
    fi

    # Split on tabs only. $'\x01' is used as the separator because it is not a
    # whitespace character, so empty fields survive the split and an empty
    # category or note is rejected instead of shifting the other fields.
    sentinel="${line//$'\t'/$'\x01'}"
    IFS=$'\x01' read -r date amount category note <<< "$sentinel" || true

    if ! row_is_valid "$date" "$amount" "$category" "$note"; then
      skipped=$((skipped + 1))
      continue
    fi

    imported=$((imported + 1))
    printf '%s\t%s\t%s\t%s%s\n' "$date" "$amount" "$category" "$note" "$eol" >> "$valid"
  done < "$src"

  if [ "$imported" -gt 0 ]; then
    if ! mkdir -p "$(dirname "$ledger")"; then
      rm -rf "$tmpdir"
      echo "import: cannot create the ledger directory: $(dirname "$ledger")" >&2
      return 2
    fi
    # A ledger whose last line has no line ending needs one before the new
    # rows are appended.
    if [ -s "$ledger" ] && [ "$(tail -c 1 -- "$ledger" | wc -l | tr -d '[:space:]')" = "0" ]; then
      printf '\n' >> "$ledger"
    fi
    if ! cat "$valid" >> "$ledger"; then
      rm -rf "$tmpdir"
      echo "import: cannot write to the ledger: $ledger" >&2
      return 2
    fi
  fi

  rm -rf "$tmpdir"

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
}
