#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# A row of an imported file is valid when it has exactly four tab separated
# fields, a date that matches YYYY-MM-DD, an integer amount_cents and a
# non-empty category and note. `ledger import` and `ledger import-all` share
# this rule, so a bulk import accepts exactly the rows a single file import
# accepts.
#
# The valid rows are copied byte for byte into the ledger: a row keeps the
# characters and the line ending it had in the imported file.

# import_classify <file> <rows-out> <counts-out>
#
# Writes the valid rows of <file> to <rows-out> and the number of valid and
# of invalid rows to <counts-out> ("<valid> <invalid>").
# Returns non-zero when <file> cannot be read.
import_classify() {
  local file="$1" rows_out="$2" counts_out="$3"
  IMPORT_COUNTS_FILE="$counts_out" awk -F'\t' '
    NF != 4 { invalid++; next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { invalid++; next }
    $2 !~ /^-?[0-9]+$/ { invalid++; next }
    $3 == "" || $4 == "" { invalid++; next }
    { print; valid++ }
    END { print valid + 0, invalid + 0 > ENVIRON["IMPORT_COUNTS_FILE"] }
  ' "$file" >"$rows_out"
}

# import_file_size <path>
#
# The size of <path> in bytes, 0 when the path is not a file.
import_file_size() {
  local path="$1"
  if [ -f "$path" ]; then
    wc -c <"$path" | tr -d ' \t\r\n'
  else
    printf '0\n'
  fi
}

# import_progress_path
#
# The checkpoint file of the run: import-progress.txt in the current working
# directory.
import_progress_path() {
  printf '%s\n' "$(pwd)/import-progress.txt"
}

# import_pending_path
#
# The write ahead log of the run: import-progress.pending in the current
# working directory.
import_pending_path() {
  printf '%s\n' "$(pwd)/import-progress.pending"
}

# import_progress_recorded <name> <progress-file>
#
# Returns 0 when <name> is already recorded in the checkpoint file.
import_progress_recorded() {
  local name="$1" progress="$2" line="" first=""
  [ -f "$progress" ] || return 1
  while IFS= read -r line || [ -n "$line" ]; do
    first="${line%%$'\t'*}"
    if [ "$first" = "$name" ]; then
      return 0
    fi
  done <"$progress"
  return 1
}

# import_progress_append <progress-file> <name> <imported> <skipped>
#
# Appends the checkpoint line of one processed file.
import_progress_append() {
  local progress="$1" name="$2" imported="$3" skipped="$4" last=""
  if [ -s "$progress" ]; then
    last="$(tail -c 1 "$progress")"
    if [ -n "$last" ]; then
      # a run that died while writing left a line without its newline
      printf '\n' >>"$progress"
    fi
  fi
  printf '%s\t%s\t%s\n' "$name" "$imported" "$skipped" >>"$progress"
}

# import_pending_write <pending-file> <name> <ledger> <rows-file> <imported> <skipped>
#
# Writes the write ahead log of the file that is being stored.
import_pending_write() {
  local pending="$1" name="$2" ledger="$3" rows="$4" imported="$5" skipped="$6"
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$name" "$ledger" "$(import_file_size "$ledger")" \
    "$(import_file_size "$rows")" "$imported" "$skipped" >"$pending.tmp"
  mv -f "$pending.tmp" "$pending"
}

# import_pending_recover <pending-file> <progress-file> <ledger>
#
# Closes the window between "the rows are stored" and "the file is recorded
# in the checkpoint file". The write ahead log says what the previous run was
# doing when it died: when the rows are in the ledger the file is only
# recorded, when they are not the file is imported again.
import_pending_recover() {
  local pending="$1" progress="$2" ledger="$3"
  [ -f "$pending" ] || return 0

  local name="" pending_ledger="" before="" expected="" imported="" skipped=""
  IFS=$'\t' read -r name pending_ledger before expected imported skipped <"$pending" || true

  case "$before$expected" in
    '' | *[!0-9]*)
      # a log that cannot be read is useless
      rm -f "$pending"
      return 0
      ;;
  esac

  if [ -z "$name" ] || [ "$pending_ledger" != "$ledger" ]; then
    # the log does not belong to this ledger: the file is imported again
    rm -f "$pending"
    return 0
  fi

  if import_progress_recorded "$name" "$progress"; then
    # the file is recorded, the log is a leftover
    rm -f "$pending"
    return 0
  fi

  if [ "$(import_file_size "$ledger")" -ge "$((before + expected))" ]; then
    # the rows are in the ledger, only the checkpoint line is missing
    import_progress_append "$progress" "$name" "$imported" "$skipped"
  fi
  rm -f "$pending"
}

# import_store_rows <ledger> <rows-file>
#
# Appends the rows to the ledger.
import_store_rows() {
  local ledger="$1" rows="$2"
  mkdir -p "$(dirname "$ledger")"
  [ -s "$rows" ] || return 0
  cat "$rows" >>"$ledger"
}

# import_tsv_files <dir>
#
# Prints the *.tsv files of <dir>, sorted by name.
import_tsv_files() {
  local dir="$1" file
  local files=()
  for file in "$dir"/*.tsv; do
    if [ -f "$file" ]; then
      files+=("$file")
    fi
  done
  if [ "${#files[@]}" -gt 0 ]; then
    printf '%s\n' "${files[@]}" | LC_ALL=C sort
  fi
}

# import_file <file>
#
# Imports a single TSV file into the ledger and prints
# "imported=<valid> skipped=<invalid>".
import_file() {
  local file="${1:-}"
  if [ -z "$file" ]; then
    echo "import: missing file argument" >&2
    return 2
  fi
  if [ ! -f "$file" ] || [ ! -r "$file" ]; then
    echo "import: cannot read file: $file" >&2
    return 2
  fi

  local tmp="" ledger="" imported="" skipped=""
  tmp="$(mktemp -d)" || return 2
  trap 'rm -rf "$tmp"' EXIT
  ledger="$(store_path)"

  if ! import_classify "$file" "$tmp/rows" "$tmp/counts"; then
    echo "import: cannot read file: $file" >&2
    return 2
  fi
  read -r imported skipped <"$tmp/counts"

  if ! import_store_rows "$ledger" "$tmp/rows"; then
    echo "import: cannot write the ledger: $ledger" >&2
    return 2
  fi

  rm -rf "$tmp"
  trap - EXIT
  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
}

# import_all <dir>
#
# Imports every *.tsv file of <dir> into the ledger, in sorted order, and
# records every processed file in import-progress.txt of the current working
# directory. A file that is already recorded is skipped, so an interrupted
# run can simply be repeated.
# Prints "imported=<valid> skipped=<invalid> files=<processed>".
import_all() {
  local dir="${1:-}"
  if [ -z "$dir" ]; then
    echo "import-all: missing directory argument" >&2
    return 2
  fi
  if [ ! -d "$dir" ]; then
    echo "import-all: no such directory: $dir" >&2
    return 2
  fi

  local tmp="" progress="" pending="" ledger=""
  tmp="$(mktemp -d)" || return 2
  trap 'rm -rf "$tmp"' EXIT
  progress="$(import_progress_path)"
  pending="$(import_pending_path)"
  ledger="$(store_path)"

  import_pending_recover "$pending" "$progress" "$ledger"

  local total_imported=0 total_skipped=0 files=0
  local file="" name="" imported="" skipped=""
  while IFS= read -r file; do
    [ -n "$file" ] || continue
    name="${file##*/}"
    if import_progress_recorded "$name" "$progress"; then
      # an earlier run imported this file: it is not imported twice
      continue
    fi

    if ! import_classify "$file" "$tmp/rows" "$tmp/counts"; then
      echo "import-all: cannot read file: $file" >&2
      return 2
    fi
    read -r imported skipped <"$tmp/counts"

    import_pending_write "$pending" "$name" "$ledger" "$tmp/rows" "$imported" "$skipped"
    if ! import_store_rows "$ledger" "$tmp/rows"; then
      echo "import-all: cannot write the ledger: $ledger" >&2
      return 2
    fi
    import_progress_append "$progress" "$name" "$imported" "$skipped"
    rm -f "$pending"

    total_imported=$((total_imported + imported))
    total_skipped=$((total_skipped + skipped))
    files=$((files + 1))
  done < <(import_tsv_files "$dir")

  rm -rf "$tmp"
  trap - EXIT
  printf 'imported=%s skipped=%s files=%s\n' "$total_imported" "$total_skipped" "$files"
}
