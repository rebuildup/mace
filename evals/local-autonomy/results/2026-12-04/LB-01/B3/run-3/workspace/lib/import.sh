#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# Row validity rules are identical to `ledger import`: a row is valid only when
# it has exactly four tab-separated fields, the date matches YYYY-MM-DD,
# amount_cents is an integer, and category and note are non-empty. Invalid rows
# are skipped.
#
# The checkpoint file lives in the current working directory and holds one
# line per imported file:
#
#     <filename><TAB><imported><TAB><skipped>
#
# A file that is named there was imported already and is skipped, so an
# interrupted run is resumed instead of repeated.
#
# The write ahead journal closes the window between storing the rows of a file
# and recording the file in the checkpoint file. It holds
# <filename><TAB><rows in the ledger before the append> and exists only while a
# file is being stored.

IMPORT_PROGRESS_FILE="import-progress.txt"
IMPORT_PENDING_FILE="import-progress.pending"

# import_classify <src> <rows-out> <counts-out>
# Writes the valid rows of <src> byte for byte to <rows-out> and
# "<valid> <invalid>" to <counts-out>. Returns 2 when <src> cannot be read.
import_classify() {
  local src="$1"
  local rows_out="$2"
  local counts_out="$3"

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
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
  ' "$src"
}

# import_progress_names <out-file>
# Writes the names of the files recorded in the checkpoint file to <out-file>,
# one per line.
import_progress_names() {
  local out="$1"

  : > "$out"
  if [ -f "$IMPORT_PROGRESS_FILE" ]; then
    awk -F'\t' 'NF > 0 { print $1 }' "$IMPORT_PROGRESS_FILE" > "$out"
  fi
}

# import_progress_record <name> <imported> <skipped>
# Appends the checkpoint line of one processed file.
import_progress_record() {
  printf '%s\t%s\t%s\n' "$1" "$2" "$3" >> "$IMPORT_PROGRESS_FILE"
}

# import_pending_write <name> <rows-before>
# Records the file that is being stored and the size of the ledger before it.
import_pending_write() {
  printf '%s\t%s\n' "$1" "$2" > "$IMPORT_PENDING_FILE"
}

# import_pending_read
# Prints "<name> <rows-before>" when the journal exists, returns 1 otherwise.
import_pending_read() {
  local name=""
  local rows=""

  [ -f "$IMPORT_PENDING_FILE" ] || return 1
  IFS=$'\t' read -r name rows < "$IMPORT_PENDING_FILE" || true
  [ -n "$name" ] || return 1
  printf '%s %s\n' "$name" "${rows:-0}"
}

# import_pending_clear
# Removes the journal, the run is over for the file it named.
import_pending_clear() {
  rm -f "$IMPORT_PENDING_FILE"
}

# import_recover_pending <done-names>
# Finishes the recovery of an interrupted run. When the journal names a file
# that is not in the checkpoint file, the rows of that file may be in the ledger
# already, so they are dropped and the file is imported again.
import_recover_pending() {
  local done="$1"
  local ledger
  local entry=""
  local name
  local rows_before
  local current

  entry="$(import_pending_read)" || entry=""
  [ -n "$entry" ] || return 0

  name="${entry%% *}"
  rows_before="${entry##* }"
  ledger="$(store_path)"

  if ! grep -Fxq -- "$name" "$done"; then
    current="$(store_rows_count "$ledger")"
    if [ "$current" -gt "$rows_before" ]; then
      store_truncate_rows "$ledger" "$rows_before"
    fi
  fi

  import_pending_clear
}

# import_file <file>
# Imports the valid rows of one TSV file into the ledger and prints
# "imported=<valid> skipped=<invalid>". Returns 2 when the file cannot be read;
# the ledger is not touched then.
import_file() {
  local file="${1:-}"

  if [ -z "$file" ]; then
    echo "import: missing file argument" >&2
    return 2
  fi

  local tmp
  tmp="$(mktemp -d)" || return 1
  local rows="$tmp/rows"
  local counts="$tmp/counts"
  local ok=""
  local sk=""

  if ! import_classify "$file" "$rows" "$counts"; then
    echo "import: cannot read file: $file" >&2
    rm -rf "$tmp"
    return 2
  fi

  read -r ok sk < "$counts" || true
  store_append_rows "$rows"

  rm -rf "$tmp"
  printf 'imported=%s skipped=%s\n' "$ok" "$sk"
}

# import_all <dir>
# Imports every *.tsv file directly inside <dir> in sorted filename order.
# The valid rows are appended to the ledger, every processed file is recorded
# in the checkpoint file, and one summary line is printed:
#
#     imported=<total valid> skipped=<total invalid> files=<files this run>
#
# The files that the checkpoint file names already are skipped, so the command
# is safe to run again after an interruption.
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
  local ledger
  ledger="$(store_path)"

  # The files an earlier run imported already.
  import_progress_names "$done"

  # The rows of a file that was stored but not recorded yet are dropped, so
  # that file is imported once and not twice.
  import_recover_pending "$done"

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
  local ok=""
  local sk=""
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    base="$(basename "$f")"
    if grep -Fxq -- "$base" "$done"; then
      continue
    fi
    if ! import_classify "$f" "$rows" "$counts"; then
      echo "import-all: cannot read file: $f" >&2
      rm -rf "$tmp"
      return 2
    fi
    read -r ok sk < "$counts" || true

    # The rows are stored before the file is recorded, so a file that is
    # recorded always has its rows in the ledger.
    import_pending_write "$base" "$(store_rows_count "$ledger")"
    store_append_rows "$rows"
    import_progress_record "$base" "$ok" "$sk"
    import_pending_clear

    total_ok=$((total_ok + ok))
    total_sk=$((total_sk + sk))
    files=$((files + 1))
  done < "$list.sorted"

  rm -rf "$tmp"
  printf 'imported=%s skipped=%s files=%s\n' "$total_ok" "$total_sk" "$files"
}
