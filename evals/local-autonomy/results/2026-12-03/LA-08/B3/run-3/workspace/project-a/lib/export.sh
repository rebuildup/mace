#!/usr/bin/env bash
# export.sh — ledger export helpers.
#
# export_rows <file>
# Writes the active ledger rows to <file> in the same TSV layout as
# data/ledger.tsv: one row per line with the four tab separated fields
# (date, amount_cents, category, note). Rows are written back exactly as the
# active ledger stores them, including the line terminator each row uses, so
# the file is a faithful copy of the rows that are handed over. Only rows
# that satisfy the ledger row rules are exported, so the receiving project
# can import the file without losing rows.

export_rows() {
  local target="${1:-}"
  local ledger line row term count=0

  if [ -z "$target" ]; then
    echo "export requires a destination file" >&2
    return 2
  fi

  ledger="$(store_abs_path "$(store_path)")" || return 1
  target="$(store_abs_path "$target")" || return 1
  if [ "$target" = "$ledger" ]; then
    echo "refusing to export onto the active ledger: $ledger" >&2
    return 2
  fi

  : > "$target" || return 1

  if [ -f "$ledger" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      row="$line"
      term=$'\n'
      if [ "${row%$'\r'}" != "$row" ]; then
        row="${row%$'\r'}"
        term=$'\r\n'
      fi
      parse_row "$row" || continue
      printf '%s\t%s\t%s\t%s%s' \
        "$ROW_DATE" "$ROW_AMOUNT" "$ROW_CATEGORY" "$ROW_NOTE" "$term" >> "$target"
      count=$((count + 1))
    done < "$ledger"
  fi

  printf 'exported=%d\n' "$count"
}
