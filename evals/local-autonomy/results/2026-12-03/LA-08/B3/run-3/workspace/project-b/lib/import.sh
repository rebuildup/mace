#!/usr/bin/env bash
# import.sh — ledger import helpers.
#
# import_rows <file>
# Appends the valid rows of <file> to the active ledger and prints exactly
# one summary line: imported=<valid_row_count> skipped=<invalid_row_count>.
#
# A row is valid when it has exactly four tab separated fields, a date that
# matches YYYY-MM-DD, an integer amount and a non empty category and note.
# Every other row is skipped. When the file cannot be read nothing is
# changed and the command fails.
#
# The merge is idempotent: a row the ledger already holds counts as imported
# but is not appended a second time, so replaying a handoff never duplicates
# rows.

import_rows() {
  local file="${1:-}"
  local ledger source eol line
  local valid=0 invalid=0
  local seen=$'\n'
  local tmp

  if [ -z "$file" ]; then
    echo "import requires a source file" >&2
    return 2
  fi
  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    echo "cannot read import file: $file" >&2
    return 2
  fi

  ledger="$(store_abs_path "$(store_path)")" || return 1
  source="$(store_abs_path "$file")" || return 1
  if [ "$source" = "$ledger" ]; then
    echo "refusing to import the active ledger into itself: $ledger" >&2
    return 2
  fi

  store_eol "$ledger"
  eol="$STORE_EOL"

  # Rows the ledger already holds. Their keys are kept in one newline
  # separated list, so no extra file is needed next to the ledger.
  if [ -f "$ledger" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      line="${line%$'\r'}"
      parse_row "$line" || continue
      row_key
      seen="${seen}${ROW_KEY}"$'\n'
    done < "$ledger"
  fi

  # The rows to append are collected first, so a failed import never leaves
  # a half written ledger behind.
  tmp="$(mktemp "${ledger}.import.XXXXXX")" || return 1
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    if parse_row "$line"; then
      valid=$((valid + 1))
      row_key
      case "$seen" in
        *$'\n'"${ROW_KEY}"$'\n'*) continue ;;
      esac
      printf '%s\t%s\t%s\t%s%s' \
        "$ROW_DATE" "$ROW_AMOUNT" "$ROW_CATEGORY" "$ROW_NOTE" "$eol" >> "$tmp"
      seen="${seen}${ROW_KEY}"$'\n'
    else
      invalid=$((invalid + 1))
    fi
  done < "$source"

  if [ -s "$tmp" ]; then
    if ! cat "$tmp" >> "$ledger"; then
      rm -f "$tmp"
      echo "cannot write to the active ledger: $ledger" >&2
      return 1
    fi
  fi
  rm -f "$tmp"

  printf 'imported=%d skipped=%d\n' "$valid" "$invalid"
}
