#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# The row validity rule lives in one place (import_scan) so that every
# import path accepts exactly the same rows:
#   - exactly four tab-separated fields
#   - date shaped YYYY-MM-DD
#   - amount_cents an integer
#   - category and note non-empty
#
# The import is replay-safe: a row the ledger already holds is not appended a
# second time, so a handoff file that is delivered twice (a reconnection after
# an interrupted delivery) cannot duplicate rows. Such a row is still counted
# as imported — the file was read and every row in it was valid — it is just
# not duplicated in the ledger.

# import_scan <file> <rows_out>
# Writes the valid rows of <file> to <rows_out> (one row per line, kept
# unchanged) and prints "<valid> <invalid>" on stdout.
import_scan() {
  local file="$1"
  local rows_out="$2"

  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    echo "cannot read: $file" >&2
    return 2
  fi

  awk -F'\t' -v out="$rows_out" '
    {
      if (NF == 4 &&
          $1 ~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ &&
          $2 ~ /^-?[0-9]+$/ &&
          $3 != "" && $4 != "") {
        print $0 > out
        ok++
      } else {
        sk++
      }
    }
    END { printf "%d %d\n", ok + 0, sk + 0 }
  ' "$file"
}

# import_new_rows <rows_file> <ledger_file> <out_file>
# Writes the rows of <rows_file> that the ledger does not hold yet.
import_new_rows() {
  local rows="$1"
  local ledger="$2"
  local out="$3"

  : > "$out"
  if [ ! -s "$rows" ]; then
    return 0
  fi
  if [ ! -s "$ledger" ]; then
    cat "$rows" > "$out"
    return 0
  fi

  awk -F'\t' '
    FILENAME == ARGV[1] { held[$0] = 1; next }
    !($0 in held)
  ' "$ledger" "$rows" > "$out"
}

# import_file <file>
# Appends the valid rows of <file> to the ledger and prints
# "imported=<valid> skipped=<invalid>".
import_file() {
  local file="$1"
  local rows_out
  local new_out
  local counts
  local ok
  local sk

  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    echo "cannot read: $file" >&2
    return 2
  fi

  rows_out="$(mktemp)"
  new_out="$(mktemp)"
  counts="$(import_scan "$file" "$rows_out")"
  read -r ok sk <<< "$counts"
  import_new_rows "$rows_out" "$(store_path)" "$new_out"
  store_append_rows "$new_out"
  rm -f "$rows_out" "$new_out"

  printf 'imported=%s skipped=%s\n' "$ok" "$sk"
}
