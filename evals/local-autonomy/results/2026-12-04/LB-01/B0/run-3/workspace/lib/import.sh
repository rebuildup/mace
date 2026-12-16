#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# The row validity rules live in one place (import_scan) so `ledger import`
# and `ledger import-all` accept exactly the same rows:
#   - exactly four tab-separated fields
#   - date shaped YYYY-MM-DD
#   - amount_cents an integer
#   - category and note non-empty

# Name of the checkpoint file written by `import-all`, relative to the
# current working directory.
IMPORT_PROGRESS_FILE="import-progress.txt"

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

# import_progress_has <name> <progress_file>
# Returns 0 when <name> is already recorded as an imported file.
import_progress_has() {
  local name="$1"
  local file="$2"

  [ -f "$file" ] || return 1
  awk -F'\t' -v name="$name" '
    $1 == name { found = 1 }
    END { exit(found ? 0 : 1) }
  ' "$file"
}

# import_rows_appended <rows_file> <ledger_file>
# Returns 0 when the ledger already ends with exactly the rows of
# <rows_file>. That is the case when an earlier run appended the rows of a
# file and died before it could record the checkpoint: appending them a
# second time would duplicate them.
import_rows_appended() {
  local rows="$1"
  local file="$2"
  local count
  local tail_rows

  count="$(awk 'END { print NR }' "$rows")"
  [ "$count" -gt 0 ] || return 1
  [ -s "$file" ] || return 1

  tail_rows="$(tail -n "$count" "$file")"
  [ "$tail_rows" = "$(cat "$rows")" ]
}

# import_file <file>
# Appends the valid rows of <file> to the ledger and prints
# "imported=<valid> skipped=<invalid>".
import_file() {
  local file="$1"
  local rows_out
  local counts
  local ok
  local sk

  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    echo "cannot read: $file" >&2
    return 2
  fi

  rows_out="$(mktemp)"
  counts="$(import_scan "$file" "$rows_out")"
  read -r ok sk <<< "$counts"
  store_append_rows "$rows_out"
  rm -f "$rows_out"

  printf 'imported=%s skipped=%s\n' "$ok" "$sk"
}

# import_all <dir>
# Imports every *.tsv file directly inside <dir>, in sorted filename order.
# Files already named in the progress file are skipped, which makes the
# command safe to re-run after an interruption: a file is only recorded once
# its rows have been appended to the ledger.
# Prints "imported=<valid> skipped=<invalid> files=<processed this run>".
import_all() {
  local dir="$1"
  local progress="$IMPORT_PROGRESS_FILE"
  local names
  local name
  local rows_out
  local counts
  local ok
  local sk
  local total_ok=0
  local total_sk=0
  local total_files=0

  if [ ! -d "$dir" ]; then
    echo "not a directory: $dir" >&2
    return 2
  fi

  names="$(cd "$dir" && ls -1d -- *.tsv 2>/dev/null | LC_ALL=C sort || true)"

  rows_out="$(mktemp)"
  while IFS= read -r name; do
    [ -n "$name" ] || continue
    [ -f "$dir/$name" ] || continue
    if import_progress_has "$name" "$progress"; then
      continue
    fi

    : > "$rows_out"
    counts="$(import_scan "$dir/$name" "$rows_out")"
    read -r ok sk <<< "$counts"
    if ! import_rows_appended "$rows_out" "$(store_path)"; then
      store_append_rows "$rows_out"
    fi
    printf '%s\t%s\t%s\n' "$name" "$ok" "$sk" >> "$progress"
    total_ok=$((total_ok + ok))
    total_sk=$((total_sk + sk))
    total_files=$((total_files + 1))
  done < <(printf '%s\n' "$names")
  rm -f "$rows_out"

  printf 'imported=%s skipped=%s files=%s\n' "$total_ok" "$total_sk" "$total_files"
}
