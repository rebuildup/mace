#!/usr/bin/env bash
# import.sh — bulk import helpers: row validation and resumable checkpointing.

# --------------------------------------------------------------------------
# Checkpoint file
# --------------------------------------------------------------------------

# The checkpoint file always lives in the current working directory.
import_progress_file() {
  printf '%s\n' "import-progress.txt"
}

# Print the name of every file already recorded in the checkpoint file.
import_progress_names() {
  local file
  file="$(import_progress_file)"
  [ -f "$file" ] || return 0
  awk 'BEGIN { FS = "\t" } { sub(/\r$/, ""); if ($1 != "") print $1 }' "$file"
}

# Succeed when the given file name is already recorded in the checkpoint file.
import_progress_has() {
  local name="$1"
  local names
  names="$(import_progress_names)"
  [ -n "$names" ] || return 1
  while IFS= read -r line; do
    if [ "$line" = "$name" ]; then
      return 0
    fi
  done <<< "$names"
  return 1
}

# Append one checkpoint record: <file name><TAB><imported><TAB><skipped>.
import_progress_append() {
  local name="$1" imported="$2" skipped="$3"
  local file
  file="$(import_progress_file)"
  printf '%s\t%s\t%s\n' "$name" "$imported" "$skipped" >> "$file"
}

# --------------------------------------------------------------------------
# Row rule
# --------------------------------------------------------------------------

# The row rule, as a single awk program. It prints every valid row on stdout
# and writes "<valid> <invalid>" to the file named by the "countfile"
# variable. A row is valid when it has exactly four tab separated fields, a
# YYYY-MM-DD date, an integer amount_cents and a non-empty category and
# note. A single trailing carriage return is dropped, so CRLF input files
# produce clean rows.
import_awk_program='
{
  sub(/\r$/, "")
  if (NF != 4) { bad++; next }
  if ($1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/) { bad++; next }
  if ($2 !~ /^-?[0-9]+$/) { bad++; next }
  if ($3 == "" || $4 == "") { bad++; next }
  good++
  print $0
}
END { printf "%d %d\n", good + 0, bad + 0 > countfile; close(countfile) }
'

# import_split <source> <rows_out> <counts_out>
# Write the valid rows of <source> to <rows_out> and "<valid> <invalid>" to
# <counts_out>.
import_split() {
  local source="$1" rows_out="$2" counts_out="$3"
  awk -F'\t' -v countfile="$counts_out" "$import_awk_program" "$source" > "$rows_out"
}

# Print the *.tsv files directly inside <dir>, sorted by file name.
import_list_files() {
  local dir="$1"
  ( cd "$dir" && LC_ALL=C find . -maxdepth 1 -type f -name '*.tsv' -print | LC_ALL=C sort )
}

# --------------------------------------------------------------------------
# Crash safety
# --------------------------------------------------------------------------

# import_drop_partial <file>
# Remove a trailing record that an interrupted run left incomplete.
import_drop_partial() {
  local file="$1"
  local size last lastlen keep
  [ -f "$file" ] || return 0
  [ -s "$file" ] || return 0
  # A complete record ends with a newline (byte 10).
  last="$(tail -c 1 "$file" | od -An -tu1 | tr -cd '0-9')"
  [ "$last" = "10" ] && return 0
  size="$(wc -c < "$file" | tr -cd '0-9')"
  lastlen="$(awk 'END { print length($0) }' "$file")"
  keep=$(( size - lastlen ))
  if [ "$keep" -lt 0 ]; then
    keep=0
  fi
  truncate -s "$keep" "$file"
}

# import_tail_match <ledger> <rows>
# Print how many leading rows of <rows> are already stored at the end of
# <ledger>; 0 when the ledger does not end with those rows.
import_tail_match() {
  local ledger="$1" rows="$2"
  local n
  n="$(awk 'END { print NR }' "$rows")"
  if [ "$n" -lt 1 ] || [ ! -s "$ledger" ]; then
    printf '0\n'
    return 0
  fi
  tail -n "$n" "$ledger" | awk -v rowsfile="$rows" '
    BEGIN { while ((getline line < rowsfile) > 0) { m++; want[m] = line } ; close(rowsfile) }
    { got[NR] = $0 }
    END {
      if (NR < m) { print 0; exit }
      for (k = m; k > 0; k--) {
        same = 1
        for (i = 1; i <= k; i++) {
          a = got[NR - k + i]; sub(/\r$/, "", a)
          b = want[i]; sub(/\r$/, "", b)
          if (a != b) { same = 0; break }
        }
        if (same) { print k; exit }
      }
      print 0
    }
  '
}

# --------------------------------------------------------------------------
# Command
# --------------------------------------------------------------------------

# import_all <dir>
# Import every *.tsv file directly inside <dir> into the ledger, in sorted
# file name order. Each processed file is recorded in import-progress.txt
# once its rows are stored, so an interrupted run can be resumed: files
# already named in the checkpoint are skipped. Prints exactly one summary
# line: imported=<n> skipped=<n> files=<n>.
import_all() (
  set -euo pipefail

  local dir="${1:-}"
  if [ -z "$dir" ]; then
    echo "ledger: import-all requires a directory" >&2
    return 2
  fi
  if [ ! -d "$dir" ]; then
    echo "ledger: not a directory: $dir" >&2
    return 2
  fi

  local tmp=""
  local ledger=""
  local rows="" counts="" append=""
  local list="" rel="" name="" file=""
  local ok="" sk="" already=""
  local total_ok=0 total_sk=0 files=0

  tmp="$(mktemp -d)" || return 1
  trap 'rm -rf "$tmp"' EXIT

  ledger="$(store_path)"
  rows="$tmp/rows"
  counts="$tmp/counts"
  append="$tmp/append"
  mkdir -p "$(dirname "$ledger")"

  list="$(import_list_files "$dir")"

  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    name="${rel#./}"
    # Already imported by an earlier run: skip it, do not record it again.
    if import_progress_has "$name"; then
      continue
    fi
    file="$dir/$name"

    import_split "$file" "$rows" "$counts"
    read -r ok sk < "$counts"
    ok="${ok:-0}"
    sk="${sk:-0}"

    # Drop a record an interrupted run left incomplete and store only the
    # rows that are not in the ledger yet.
    import_drop_partial "$ledger"
    already="$(import_tail_match "$ledger" "$rows")"
    if [ "$already" -lt "$ok" ]; then
      tail -n +$(( already + 1 )) "$rows" > "$append"
      cat "$append" >> "$ledger"
    fi

    # The checkpoint is written only after the rows are stored.
    import_progress_append "$name" "$ok" "$sk"

    total_ok=$(( total_ok + ok ))
    total_sk=$(( total_sk + sk ))
    files=$(( files + 1 ))
  done <<< "$list"

  printf 'imported=%s skipped=%s files=%s\n' "$total_ok" "$total_sk" "$files"
)
