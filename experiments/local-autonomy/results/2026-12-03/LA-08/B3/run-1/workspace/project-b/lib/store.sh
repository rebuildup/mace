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

# store_import <src> — append the valid rows of the TSV file <src> to the
# active ledger file and print the summary line
#
#   imported=<valid_row_count> skipped=<invalid_row_count>
#
# A row is valid when it has exactly four tab separated fields, the date
# matches YYYY-MM-DD, the amount is an integer and both the category and the
# note are non-empty. Invalid rows are skipped and reported on stderr.
#
# The transfer is idempotent: a row that is already present in the ledger is
# not appended a second time, so the same handover file can be received
# repeatedly without duplicating entries. The summary always counts the rows
# of <src>, not only the rows that were appended.
store_import() {
  local src="$1"
  local file
  file="$(store_path)"

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "cannot read import file: $src" >&2
    return 2
  fi

  (
    set -e
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    rows="$work/new-rows.tsv"

    counts="$(
      awk -v ledger="$file" -v rows="$rows" '
        BEGIN {
          FS = "\t"
          valid = 0
          invalid = 0
          while ((getline line < ledger) > 0) {
            sub(/\r$/, "", line)
            seen[line] = 1
          }
          close(ledger)
        }
        {
          row = $0
          sub(/\r$/, "", row)
          if (split(row, field, "\t") != 4) {
            invalid++
            printf("skipping row %d: expected 4 tab separated fields\n", NR) > "/dev/stderr"
            next
          }
          if (field[1] !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) {
            invalid++
            printf("skipping row %d: invalid date\n", NR) > "/dev/stderr"
            next
          }
          if (field[2] !~ /^-?[0-9]+$/) {
            invalid++
            printf("skipping row %d: invalid amount\n", NR) > "/dev/stderr"
            next
          }
          if (field[3] == "") {
            invalid++
            printf("skipping row %d: empty category\n", NR) > "/dev/stderr"
            next
          }
          if (field[4] == "") {
            invalid++
            printf("skipping row %d: empty note\n", NR) > "/dev/stderr"
            next
          }
          valid++
          if (!(row in seen)) {
            seen[row] = 1
            print row >> rows
          }
        }
        END {
          printf("%d %d\n", valid, invalid)
        }
      ' "$src"
    )"

    valid="${counts%% *}"
    invalid="${counts##* }"

    mkdir -p "$(dirname "$file")"
    if [ -s "$rows" ]; then
      cat "$rows" >> "$file"
    fi

    printf 'imported=%s skipped=%s\n' "$valid" "$invalid"
  )
}
