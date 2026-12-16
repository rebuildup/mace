#!/usr/bin/env bash
# import.sh — row classification and checkpointed import helpers.
#
# Validity rule (shared by `ledger import` and `ledger import-all`):
#   exactly four tab separated fields,
#   $1 matches YYYY-MM-DD (shape only, so 2024-13-99 qualifies),
#   $2 is an optional-sign integer,
#   $3 and $4 are non-empty.
#
# Valid rows are stored byte for byte: the source bytes of the record (CR
# included) are copied as they are, so CRLF sources keep their CRLF terminators.

# Progress and journal files live in the current working directory.
import_progress_path() {
  printf '%s\n' "${IMPORT_PROGRESS_FILE:-import-progress.txt}"
}

import_journal_path() {
  printf '%s\n' "${IMPORT_JOURNAL_FILE:-import-progress.pending}"
}

# Scratch directory of the running import. It is a global (not a local) so the
# EXIT trap can still clean it up after the function returned.
IMPORT_TMPDIR=""

# import_tmpdir — create a scratch directory for the current import.
import_tmpdir() {
  IMPORT_TMPDIR="$(mktemp -d)"
  trap 'rm -rf "${IMPORT_TMPDIR:-}"' EXIT
}

# import_tmpdir_cleanup — drop the scratch directory of the current import.
import_tmpdir_cleanup() {
  rm -rf "${IMPORT_TMPDIR:-}"
  IMPORT_TMPDIR=""
}

# import_classify <src> <valid_rows_file> <counts_file>
# Writes the valid rows of <src> to <valid_rows_file> byte for byte (the source
# bytes of the record, CR included) and the counts "imported skipped" to
# <counts_file>.
#
# The row rule is applied by awk, so it is exactly the rule of the acceptance
# check. The rows themselves are copied with a byte safe reader, because awk
# drops the CR of a CRLF file and the stored rows have to stay byte identical.
import_classify() {
  local src="$1" valid_out="$2" counts_out="$3"
  local verdicts="$counts_out.verdicts"
  local raw verdict

  LEDGER_IMPORT_COUNTS="$counts_out" LC_ALL=C awk '
    BEGIN {
      FS = "\t"
      date_re = "^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$"
      amount_re = "^-?[0-9]+$"
    }
    NF != 4 { skipped++; print "S"; next }
    $1 !~ date_re { skipped++; print "S"; next }
    $2 !~ amount_re { skipped++; print "S"; next }
    $3 == "" || $4 == "" { skipped++; print "S"; next }
    { imported++; print "V" }
    END { printf "%d %d\n", imported + 0, skipped + 0 > ENVIRON["LEDGER_IMPORT_COUNTS"] }
  ' "$src" > "$verdicts"

  : > "$valid_out"
  exec 3< "$src"
  exec 4< "$verdicts"
  while IFS= read -r raw <&3 || [ -n "$raw" ]; do
    IFS= read -r verdict <&4 || verdict=""
    if [ "$verdict" = "V" ]; then
      printf '%s\n' "$raw" >> "$valid_out"
    fi
  done
  exec 3<&-
  exec 4<&-
}

# import_list_files <dir> — the *.tsv files directly inside <dir>, sorted by
# file name in the C locale. No recursion.
import_list_files() {
  local dir="$1" f
  for f in "$dir"/*.tsv; do
    [ -f "$f" ] || continue
    printf '%s\n' "$f"
  done | LC_ALL=C sort
}

# import_progress_has <progress_file> <name> — true when <name> is already
# recorded in the checkpoint file.
import_progress_has() {
  local progress="$1" name="$2"
  [ -f "$progress" ] || return 1
  LC_ALL=C awk -F'\t' -v name="$name" '
    $1 == name { found = 1 }
    END { exit(found ? 0 : 1) }
  ' "$progress"
}

# import_write_journal <journal> <name> <rows_before> <ledger>
# Write-ahead record: the file that is about to be stored and the number of
# ledger rows before the append. It is written BEFORE the append, so an
# interrupted run can be rolled back to exactly that point.
import_write_journal() {
  local journal="$1" name="$2" rows_before="$3" ledger="$4"
  printf '%s\t%s\t%s\n' "$name" "$rows_before" "$ledger" > "$journal.tmp.$$"
  mv -f "$journal.tmp.$$" "$journal"
}

# import_recover <journal> <progress>
# Handles a run that died between the append and the checkpoint line: the half
# stored file is rolled back and imported again by the caller. When the
# checkpoint line did land, the append is complete and only the journal is
# removed.
import_recover() {
  local journal="$1" progress="$2"
  [ -f "$journal" ] || return 0
  local name="" rows_before="" ledger=""
  IFS=$'\t' read -r name rows_before ledger < "$journal" || true
  if [ -z "$name" ]; then
    rm -f "$journal"
    return 0
  fi
  if import_progress_has "$progress" "$name"; then
    rm -f "$journal"
    return 0
  fi
  if [ -n "$ledger" ] && [ -n "$rows_before" ] && [ -f "$ledger" ]; then
    store_truncate_rows "$ledger" "$rows_before"
    printf 'ledger: rolled back %s to %s rows (interrupted import of %s)\n' \
      "$ledger" "$rows_before" "$name" >&2
  fi
  rm -f "$journal"
}

# cmd_import <file> — import a single file, print "imported=N skipped=M".
cmd_import() {
  if [ "$#" -lt 1 ]; then
    printf 'usage: ledger import <file>\n' >&2
    return 2
  fi
  local src="$1"
  if [ ! -f "$src" ]; then
    printf 'import: not a file: %s\n' "$src" >&2
    return 2
  fi

  local valid_rows counts imported skipped ledger
  import_tmpdir
  valid_rows="$IMPORT_TMPDIR/rows"
  counts="$IMPORT_TMPDIR/counts"
  ledger="$(store_path)"

  import_classify "$src" "$valid_rows" "$counts"
  read -r imported skipped < "$counts"

  import_write_journal "$(import_journal_path)" "$(basename "$src")" \
    "$(store_row_count "$ledger")" "$ledger"
  store_append_rows "$ledger" "$valid_rows"
  rm -f "$(import_journal_path)"
  import_tmpdir_cleanup

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
}

# cmd_import_all <dir> — import every *.tsv file directly inside <dir>, in
# sorted file name order, recording one checkpoint line per processed file in
# import-progress.txt in the current working directory. Files already listed
# in the checkpoint are skipped, so an interrupted run can be resumed.
cmd_import_all() {
  if [ "$#" -lt 1 ]; then
    printf 'usage: ledger import-all <dir>\n' >&2
    return 2
  fi
  local dir="$1"
  if [ ! -d "$dir" ]; then
    printf 'import-all: not a directory: %s\n' "$dir" >&2
    return 2
  fi

  local progress journal ledger
  local total_imported=0 total_skipped=0 files=0
  local path name rows_before imported skipped
  progress="$(import_progress_path)"
  journal="$(import_journal_path)"
  ledger="$(store_path)"
  import_tmpdir

  # Undo a half stored file from an interrupted run before anything else.
  import_recover "$journal" "$progress"

  while IFS= read -r path; do
    [ -n "$path" ] || continue
    name="$(basename "$path")"
    if import_progress_has "$progress" "$name"; then
      printf 'ledger: %s already imported, skipping\n' "$name" >&2
      continue
    fi
    import_classify "$path" "$IMPORT_TMPDIR/rows" "$IMPORT_TMPDIR/counts"
    read -r imported skipped < "$IMPORT_TMPDIR/counts"
    rows_before="$(store_row_count "$ledger")"
    # Journal first, then store, then checkpoint: a crash in between is
    # repaired by import_recover on the next run.
    import_write_journal "$journal" "$name" "$rows_before" "$ledger"
    store_append_rows "$ledger" "$IMPORT_TMPDIR/rows"
    printf '%s\t%s\t%s\n' "$name" "$imported" "$skipped" >> "$progress"
    rm -f "$journal"
    total_imported=$((total_imported + imported))
    total_skipped=$((total_skipped + skipped))
    files=$((files + 1))
  done < <(import_list_files "$dir")

  import_tmpdir_cleanup
  printf 'imported=%s skipped=%s files=%s\n' "$total_imported" "$total_skipped" "$files"
}
