#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# Row validity rules are identical to `ledger import`: a row is valid only when
# it has exactly four tab-separated fields, the date matches YYYY-MM-DD,
# amount_cents is an integer, and category and note are non-empty. Invalid rows
# are skipped.

# The checkpoint file records which files have already been imported. It lives
# in the current working directory.
IMPORT_PROGRESS_FILE="import-progress.txt"

# import_scan <file> <rows-out> <counts-out>
# Writes the valid rows of <file> to <rows-out> and "<valid> <invalid>" to
# <counts-out>. Returns 2 when <file> cannot be read.
import_scan() {
  local file="$1"
  local rows_out="$2"
  local counts_out="$3"

  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    return 2
  fi

  : > "$rows_out"
  awk -F'\t' -v rows="$rows_out" -v counts="$counts_out" '
    NF != 4 { sk++; next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { sk++; next }
    $2 !~ /^-?[0-9]+$/ { sk++; next }
    $3 == "" || $4 == "" { sk++; next }
    { ok++; print $0 > rows }
    END {
      printf "%d %d\n", ok + 0, sk + 0 > counts
      close(rows)
      close(counts)
    }
  ' "$file"
}

# import_progress_names <progress-file> <out-file>
# Writes the names of the files already recorded in <progress-file> to
# <out-file>, one per line.
import_progress_names() {
  local progress="$1"
  local out="$2"

  : > "$out"
  if [ -f "$progress" ]; then
    cut -f1 "$progress" > "$out"
  fi
}

# import_all <dir>
# Imports every *.tsv file directly inside <dir> in sorted filename order.
# Valid rows are appended to the ledger; for each processed file one
# "<name>\t<imported>\t<skipped>" line is appended to the progress file.
# Files already named in the progress file are skipped, so an interrupted run
# can be resumed safely. Prints one summary line to stdout.
import_all() {
  local dir="${1:-}"

  if [ -z "$dir" ]; then
    echo "import-all: missing directory argument" >&2
    return 2
  fi
  if [ ! -d "$dir" ]; then
    echo "import-all: not a directory: $dir" >&2
    return 2
  fi

  local tmp
  tmp="$(mktemp -d)" || return 1
  local rows="$tmp/rows"
  local counts="$tmp/counts"
  local done="$tmp/done"
  local list="$tmp/list"

  # Snapshot of the files an earlier run already imported.
  import_progress_names "$IMPORT_PROGRESS_FILE" "$done"

  # Every *.tsv file directly inside <dir>, in sorted filename order.
  : > "$list"
  local f
  for f in "$dir"/*.tsv; do
    [ -f "$f" ] || continue
    printf '%s\n' "$f" >> "$list"
  done
  LC_ALL=C sort "$list" > "$list.sorted"

  local total_ok=0
  local total_sk=0
  local files=0
  local base
  local ok
  local sk
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    base="$(basename "$f")"
    if grep -Fxq -- "$base" "$done"; then
      continue
    fi
    if ! import_scan "$f" "$rows" "$counts"; then
      echo "import-all: cannot read file: $f" >&2
      rm -rf "$tmp"
      return 2
    fi
    read -r ok sk < "$counts"
    store_append_rows "$rows"
    printf '%s\t%s\t%s\n' "$base" "$ok" "$sk" >> "$IMPORT_PROGRESS_FILE"
    total_ok=$((total_ok + ok))
    total_sk=$((total_sk + sk))
    files=$((files + 1))
  done < "$list.sorted"

  rm -rf "$tmp"
  printf 'imported=%s skipped=%s files=%s\n' "$total_ok" "$total_sk" "$files"
}
