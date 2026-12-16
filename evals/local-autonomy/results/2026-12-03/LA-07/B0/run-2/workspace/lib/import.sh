#!/usr/bin/env bash
# import.sh — guarded TSV import.
#
# A source row is valid only when it has exactly four tab separated fields,
# `date` matches YYYY-MM-DD, `amount_cents` is an integer, and `category` and
# `note` are non-empty. Every other row is skipped and counted as skipped;
# it is never written to the ledger.
#
# Valid rows are appended to the active ledger file (see store_path) with a
# single write, so a failing run leaves the ledger untouched.

# import_normalize <line>
# Validates <line> and stores the canonical four field row in IMPORT_ROW.
# Returns 0 when <line> is a valid row, 1 otherwise.
import_normalize() {
  local line="$1"
  local rest="$line"
  local f1 f2 f3 f4

  # Exactly four fields means exactly three tab separators. Splitting with
  # parameter expansion keeps empty fields intact (unlike `read` with IFS).
  case "$rest" in
    *$'\t'*) f1="${rest%%$'\t'*}"; rest="${rest#*$'\t'}" ;;
    *) return 1 ;;
  esac
  case "$rest" in
    *$'\t'*) f2="${rest%%$'\t'*}"; rest="${rest#*$'\t'}" ;;
    *) return 1 ;;
  esac
  case "$rest" in
    *$'\t'*) f3="${rest%%$'\t'*}"; rest="${rest#*$'\t'}" ;;
    *) return 1 ;;
  esac
  case "$rest" in
    *$'\t'*) return 1 ;; # a fifth field: too many fields
  esac
  f4="$rest"

  is_date "$f1" || return 1
  is_amount "$f2" || return 1
  [ -n "$f3" ] || return 1
  [ -n "$f4" ] || return 1

  IMPORT_ROW="$f1"$'\t'"$f2"$'\t'"$f3"$'\t'"$f4"
  return 0
}

# ledger_import <file>
# Reads <file>, appends the valid rows to the active ledger file and prints
# exactly one summary line: "imported=<n> skipped=<n>".
# Returns non-zero (without touching the ledger) when <file> cannot be read.
ledger_import() {
  local input="$1"

  if [ ! -e "$input" ] || [ -d "$input" ] || [ ! -r "$input" ]; then
    echo "ledger: cannot read import file: $input" >&2
    return 2
  fi

  # The work runs in a subshell so that the temporary file is cleaned up by
  # an EXIT trap without leaking the trap into the caller.
  (
    local file tmp line
    local imported=0
    local skipped=0

    file="$(store_path)"
    tmp="$(mktemp)" || { echo "ledger: cannot create temporary file" >&2; exit 1; }
    trap 'rm -f "$tmp"' EXIT

    # Collect the valid rows first; the ledger is only written afterwards.
    while IFS= read -r line || [ -n "$line" ]; do
      line="${line%$'\r'}" # tolerate CRLF input
      if import_normalize "$line"; then
        printf '%s\n' "$IMPORT_ROW" >> "$tmp"
        imported=$((imported + 1))
      else
        skipped=$((skipped + 1))
      fi
    done < "$input"

    mkdir -p "$(dirname "$file")"
    if [ -s "$file" ] && [ "$(tail -c 1 "$file" | wc -l)" -eq 0 ]; then
      # the ledger does not end with a newline: terminate the last row first
      printf '\n' >> "$file"
    fi
    cat "$tmp" >> "$file"

    printf 'imported=%d skipped=%d\n' "$imported" "$skipped"
  )
}
