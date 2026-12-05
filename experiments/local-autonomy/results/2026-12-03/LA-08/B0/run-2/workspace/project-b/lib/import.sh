#!/usr/bin/env bash
# import.sh — handoff import helpers.
#
# import_ledger <file>
# Reads a TSV file with the same four columns as data/ledger.tsv (date,
# amount_cents, category, note) and merges the valid rows into the active
# ledger. Exactly one summary line is printed:
#
#   imported=<valid rows> skipped=<invalid rows>
#
# A row is valid only when it has exactly four tab separated fields, the date
# matches YYYY-MM-DD, amount_cents is an integer and category and note are
# non-empty. Invalid rows are skipped. A file that cannot be read is an error
# and leaves the ledger unchanged.
#
# Rows that are already in the ledger are accepted but not appended a second
# time, so importing the same export twice does not duplicate data: the
# summary stays the same and the ledger keeps one copy of every row.

# row_is_valid <date> <amount_cents> <category> <note>
# Returns 0 when the row satisfies the import validation rules.
row_is_valid() {
  local date="$1"
  local amount="$2"
  local category="$3"
  local note="$4"

  parse_date "$date" 2>/dev/null || return 1
  parse_amount "$amount" 2>/dev/null || return 1
  [ -n "$category" ] || return 1
  [ -n "$note" ] || return 1
  return 0
}

# import_ledger <file>
import_ledger() {
  local src="$1"
  local ledger
  local known
  local tmpdir
  local line
  local tabs
  local fields
  local sentinel
  local date
  local amount
  local category
  local note
  local row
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
    echo "import: cannot create temporary directory" >&2
    return 1
  fi
  known="$tmpdir/known.tsv"

  # Snapshot of the rows the ledger already holds. It is taken before the
  # import so that a row already present is accepted but not appended again.
  if [ -f "$ledger" ]; then
    if ! tr -d '\r' < "$ledger" > "$known"; then
      rm -rf "$tmpdir"
      echo "import: cannot read ledger: $ledger" >&2
      return 1
    fi
  else
    : > "$known"
  fi

  if ! mkdir -p "$(dirname "$ledger")"; then
    rm -rf "$tmpdir"
    echo "import: cannot create ledger directory: $(dirname "$ledger")" >&2
    return 1
  fi

  while IFS= read -r line || [ -n "$line" ]; do
    # Accept CRLF input as well as LF input.
    line="${line%$'\r'}"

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
    IFS=$'\x01' read -r date amount category note <<< "$sentinel"

    if ! row_is_valid "$date" "$amount" "$category" "$note"; then
      skipped=$((skipped + 1))
      continue
    fi

    imported=$((imported + 1))
    row="${date}"$'\t'"${amount}"$'\t'"${category}"$'\t'"${note}"

    if ! grep -Fxq -- "$row" "$known"; then
      if ! printf '%s\n' "$row" >> "$ledger"; then
        rm -rf "$tmpdir"
        echo "import: cannot write to ledger: $ledger" >&2
        return 1
      fi
    fi
  done < "$src"

  rm -rf "$tmpdir"

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
}
