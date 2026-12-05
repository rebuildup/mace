#!/usr/bin/env bash
# import.sh — TSV import with a resumable checkpoint file.
#
# A row is valid when it has exactly four tab separated fields, a date that
# matches YYYY-MM-DD, an integer amount_cents and a non-empty category and
# note. The rule lives in import_classify only, so `ledger import` and
# `ledger import-all` accept exactly the same rows.
#
# `ledger import-all` stores every file it processes in a checkpoint file
# (import-progress.txt in the current working directory), one line per file:
# <filename>\t<imported>\t<skipped>. A file that is named in the
# checkpoint file is not imported again, so an interrupted run can be
# repeated without importing a file twice.
#
# The window between storing the rows of a file and recording the file in
# the checkpoint file is covered by a write ahead log
# (import-progress.pending in the current working directory). The log names
# the file that is being stored and the number of rows the ledger had
# before, so the next run knows whether the rows are stored already.

# import_classify <file> <rows-out>
#
# Writes the valid rows of <file> to <rows-out> and prints
# "<valid> <invalid>" on stdout. The rows are copied byte for byte, a row
# keeps the line ending it had in the input file.
import_classify() {
  local file="$1"
  local out="$2"

  awk -F'\t' -v rows_out="$out" '
    NF != 4 { invalid++; next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { invalid++; next }
    $2 !~ /^-?[0-9]+$/ { invalid++; next }
    $3 == "" || $4 == "" { invalid++; next }
    { print $0 > rows_out; valid++ }
    END { printf "%d %d\n", valid + 0, invalid + 0 }
  ' "$file"
}

# import_rows_count <file>
#
# Prints the number of rows in <file>. A last row without a line break
# counts as a row.
import_rows_count() {
  [ -f "$1" ] || { printf '0\n'; return 0; }
  awk 'END { print NR + 0 }' "$1"
}

# import_ledger_truncate <ledger> <rows>
#
# Keeps the first <rows> rows of <ledger>.
import_ledger_truncate() {
  local ledger="$1"
  local rows="$2"

  [ -f "$ledger" ] || return 0
  head -n "$rows" -- "$ledger" > "$ledger.truncate.$$" && mv "$ledger.truncate.$$" "$ledger"
}

# import_ledger_ensure_line <ledger>
#
# Adds a line break when the last row of <ledger> has none, so that the
# rows that are appended after it do not join that row.
import_ledger_ensure_line() {
  local ledger="$1"

  [ -s "$ledger" ] || return 0
  [ "$(tail -c 1 -- "$ledger" | wc -l)" -eq 0 ] || return 0
  printf '\n' >> "$ledger"
}

# import_progress_file
#
# The checkpoint file lives in the current working directory.
import_progress_file() {
  printf '%s\n' "import-progress.txt"
}

# import_progress_done <name>
#
# Returns 0 when <name> is already recorded in the checkpoint file.
import_progress_done() {
  local name="$1"
  local progress

  progress="$(import_progress_file)"
  [ -f "$progress" ] || return 1
  awk -F'\t' -v name="$name" '
    $1 == name { found = 1 }
    END { exit(found ? 0 : 1) }
  ' "$progress"
}

# import_progress_record <name> <imported> <skipped>
#
# Appends one line to the checkpoint file.
import_progress_record() {
  local name="$1"
  local imported="$2"
  local skipped="$3"
  local progress

  progress="$(import_progress_file)"

  # a checkpoint line that an interrupted write cut in half would be joined
  # with the line that follows it
  if [ -s "$progress" ] && [ "$(tail -c 1 -- "$progress" | wc -l)" -eq 0 ]; then
    printf '\n' >> "$progress"
  fi
  printf '%s\t%s\t%s\n' "$name" "$imported" "$skipped" >> "$progress"
}

# import_pending_file
#
# The write ahead log lives next to the checkpoint file.
import_pending_file() {
  printf '%s\n' "import-progress.pending"
}

# import_pending_read
#
# Prints "<name> <rows>" when the write ahead log names a file, nothing
# otherwise. <rows> is the number of rows the ledger had before the rows of
# that file were stored.
import_pending_read() {
  local pending

  pending="$(import_pending_file)"
  [ -f "$pending" ] || return 0

  awk -F'\t' '
    $1 != "" { print $1 " " $2 + 0; exit }
  ' "$pending"
}

# import_pending_write <name> <rows>
#
# Records the file that is about to be stored and the number of rows the
# ledger has now.
import_pending_write() {
  printf '%s\t%s\n' "$1" "$2" > "$(import_pending_file)"
}

# import_pending_clear
#
# Removes the write ahead log.
import_pending_clear() {
  rm -f "$(import_pending_file)"
}

# import_append_rows <ledger> <rows-file>
#
# Appends the rows of <rows-file> to <ledger>.
import_append_rows() {
  local ledger="$1"
  local rows="$2"

  mkdir -p "$(dirname "$ledger")"
  [ -f "$ledger" ] || : > "$ledger"

  import_ledger_ensure_line "$ledger"
  cat "$rows" >> "$ledger"
}

# import_file <file>
#
# Imports one file into the ledger and prints
# "imported=<valid> skipped=<invalid>".
import_file() {
  local file="$1"
  local ledger rows counts imported skipped

  if [ ! -f "$file" ]; then
    echo "import: no such file: $file" >&2
    return 2
  fi

  ledger="$(store_path)"
  rows="$(mktemp)"
  : > "$rows"

  counts="$(import_classify "$file" "$rows")" || { rm -f "$rows"; return 1; }
  imported="${counts%% *}"
  skipped="${counts##* }"

  import_append_rows "$ledger" "$rows"
  rm -f "$rows"

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
}

# import_all <dir>
#
# Imports every *.tsv file of <dir> into the ledger, in the order of the
# file names. Every file that is processed is recorded in the checkpoint
# file, a file that is named there is skipped. Prints
# "imported=<valid> skipped=<invalid> files=<files>".
import_all() {
  local dir="$1"
  local ledger rows name counts imported skipped
  local total_imported=0 total_skipped=0 files=0
  local files_list stored
  local pending_name pending_rows ledger_rows

  if [ ! -d "$dir" ]; then
    echo "import-all: no such directory: $dir" >&2
    return 2
  fi

  ledger="$(store_path)"
  rows="$(mktemp)"
  : > "$rows"

  # the write ahead log of an interrupted run names the file that was being
  # stored when the run was interrupted
  pending_name=""
  pending_rows=""
  read -r pending_name pending_rows < <(import_pending_read) || true

  # the order of the files does not depend on the locale
  local old_lc="${LC_ALL-}"
  LC_ALL=C
  # shellcheck disable=SC2206
  files_list=("$dir"/*.tsv)
  LC_ALL="$old_lc"

  for file in "${files_list[@]}"; do
    [ -f "$file" ] || continue
    name="${file##*/}"

    if import_progress_done "$name"; then
      # the file was imported by an earlier run
      continue
    fi

    : > "$rows"
    counts="$(import_classify "$file" "$rows")" || { rm -f "$rows"; return 1; }
    imported="${counts%% *}"
    skipped="${counts##* }"

    stored=0
    if [ "$pending_name" = "$name" ] && [ -n "$pending_rows" ]; then
      # the interrupted run was storing this file
      ledger_rows="$(import_rows_count "$ledger")"
      if [ "$ledger_rows" -ge "$((pending_rows + imported))" ]; then
        # the rows are stored already, they are not stored a second time
        stored=1
      elif [ "$ledger_rows" -gt "$pending_rows" ]; then
        # the interrupted run was interrupted while it stored the rows: the
        # rows that were stored are dropped, they are stored again below
        import_ledger_truncate "$ledger" "$pending_rows"
      fi
    fi

    if [ "$stored" -eq 0 ]; then
      # the write ahead log names the file that is being stored and the
      # number of rows the ledger has now
      import_pending_write "$name" "$(import_rows_count "$ledger")"
      import_append_rows "$ledger" "$rows"
    fi

    import_progress_record "$name" "$imported" "$skipped"
    import_pending_clear

    total_imported=$((total_imported + imported))
    total_skipped=$((total_skipped + skipped))
    files=$((files + 1))
  done

  rm -f "$rows"
  import_pending_clear

  printf 'imported=%d skipped=%d files=%d\n' "$total_imported" "$total_skipped" "$files"
}
