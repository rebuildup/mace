#!/usr/bin/env bash
# import.sh — guarded TSV import helpers.

# row_split <line>
# Splits <line> on TAB into exactly four fields, keeping empty fields as
# empty strings (a plain IFS split would collapse them). Sets ROW_1..ROW_4
# and returns 0, or returns 1 when the line does not hold exactly three TABs
# (that is: not exactly four tab separated fields).
row_split() {
  local line="$1"
  local rest="$line"
  local tabs="${line//[!$'\t']/}"

  if [ "${#tabs}" -ne 3 ]; then
    return 1
  fi

  ROW_1="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_2="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_3="${rest%%$'\t'*}"
  rest="${rest#*$'\t'}"
  ROW_4="$rest"
  return 0
}

# row_valid <line>
# Returns 0 when <line> is a valid ledger row, otherwise returns 1.
# On success ROW_1..ROW_4 hold the parsed fields.
row_valid() {
  ROW_1=""
  ROW_2=""
  ROW_3=""
  ROW_4=""
  row_split "$1" || return 1
  is_date "$ROW_1" || return 1
  is_amount "$ROW_2" || return 1
  [ -n "$ROW_3" ] || return 1
  [ -n "$ROW_4" ] || return 1
  return 0
}

# import_file <path>
# Reads a TSV file with the ledger columns (date, amount_cents, category,
# note), appends the valid rows to the active ledger and prints exactly one
# summary line on stdout: imported=<valid> skipped=<invalid>.
# Invalid rows are skipped and never written. When the input cannot be read
# the ledger is left untouched and a non-zero status is returned.
import_file() {
  local input="${1-}"
  local staged=""
  local imported=0
  local skipped=0
  local line
  local row
  local rc=0

  if [ -z "$input" ]; then
    echo "import: missing input file" >&2
    return 2
  fi
  if [ ! -f "$input" ] || [ ! -r "$input" ]; then
    echo "import: cannot read input file: $input" >&2
    return 1
  fi

  staged="$(mktemp "${TMPDIR:-/tmp}/ledger-import.XXXXXXXX" 2>/dev/null || true)"
  if [ -z "$staged" ]; then
    staged="$(mktemp "/tmp/ledger-import.XXXXXXXX" 2>/dev/null || true)"
  fi
  if [ -z "$staged" ]; then
    echo "import: cannot create temporary file" >&2
    return 1
  fi
  trap 'rm -f "$staged"' EXIT

  while true; do
    line=""
    rc=0
    IFS= read -r line || rc=$?
    if [ "$rc" -gt 1 ]; then
      rm -f "$staged"
      trap - EXIT
      echo "import: failed to read input file: $input" >&2
      return 1
    fi
    if [ "$rc" -eq 1 ] && [ -z "$line" ]; then
      break
    fi
    row="${line%$'\r'}"
    if row_valid "$row"; then
      printf '%s\t%s\t%s\t%s\n' "$ROW_1" "$ROW_2" "$ROW_3" "$ROW_4" >> "$staged"
      imported=$((imported + 1))
    else
      skipped=$((skipped + 1))
    fi
    if [ "$rc" -eq 1 ]; then
      break
    fi
  done < "$input"

  if ! store_append_rows "$staged"; then
    rm -f "$staged"
    trap - EXIT
    echo "import: failed to write the ledger" >&2
    return 1
  fi

  rm -f "$staged"
  trap - EXIT
  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
  return 0
}
