#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# Shared row rule: a ledger row is valid when it has exactly four tab
# separated fields, the date matches YYYY-MM-DD, the amount is an integer,
# and the category and the note are non empty.  `ledger import` and
# `ledger import-all` both use this rule.

# import_progress_file — path of the checkpoint file.  It always lives in the
# current working directory so that an interrupted run can be resumed from
# the directory the command was started in.
import_progress_file() {
  printf '%s\n' "import-progress.txt"
}

# import_pending_file — path of the write ahead journal.  It holds the
# transaction that is currently in flight, so that a run which was killed
# between appending the rows of a file and recording the file in the
# checkpoint file can be finished without importing the file twice.
import_pending_file() {
  printf '%s\n' "import-progress.pending"
}

# import_rows <src> <dst>
# Classifies every row of <src> and writes the valid rows to <dst> (tab
# separated, LF terminated, one trailing CR removed).  Prints
# "<imported> <skipped>".
import_rows() {
  local src="$1"
  local dst="$2"

  awk -v dst="$dst" '
    BEGIN { FS = "\t" }
    {
      if (NF != 4) { skipped++; next }
      if ($1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) { skipped++; next }
      if ($2 !~ /^-?[0-9]+$/) { skipped++; next }
      if ($3 == "") { skipped++; next }
      if ($4 == "") { skipped++; next }
      note = $4
      sub(/\r$/, "", note)
      printf("%s\t%s\t%s\t%s\n", $1, $2, $3, note) > dst
      imported++
    }
    END { printf "%d %d\n", imported + 0, skipped + 0 }
  ' "$src"
}

# import_progress_names <progress_file>
# Prints the name of every file that is already recorded in the checkpoint
# file, one per line.
import_progress_names() {
  local progress="$1"
  [ -f "$progress" ] || return 0

  local line
  local name
  while IFS= read -r line || [ -n "$line" ]; do
    [ -n "$line" ] || continue
    name="${line%%$'\t'*}"
    # tolerate a checkpoint file that was edited with CRLF line endings
    printf '%s\n' "${name%$'\r'}"
  done < "$progress"
}

# import_journal_write <ledger> <offset> <bytes> <name>
# Records the transaction that is about to be committed: the ledger, the
# size of the ledger before the append, the size of the block that is
# appended, and the name of the file the block belongs to.
import_journal_write() {
  printf '%s|%s|%s|%s\n' "$1" "$2" "$3" "$4" > "$(import_pending_file)"
}

# import_journal_read — prints the recorded transaction, nothing when there
# is none.
import_journal_read() {
  local pending
  pending="$(import_pending_file)"
  [ -f "$pending" ] || return 0

  local line
  IFS= read -r line < "$pending" || true
  [ -n "$line" ] || return 0
  printf '%s\n' "$line"
}

# import_journal_clear — drops the recorded transaction.
import_journal_clear() {
  rm -f "$(import_pending_file)"
}

# ledger_size <file> — size of <file> in bytes, 0 when it does not exist.
ledger_size() {
  if [ -f "$1" ]; then
    wc -c < "$1" | tr -d ' '
  else
    printf '0\n'
  fi
}

# ledger_truncate <file> <size> — cuts <file> back to <size> bytes.
ledger_truncate() {
  local file="$1"
  local size="$2"
  local tmp="$file.trunc.$$"
  head -c "$size" "$file" > "$tmp" && mv "$tmp" "$file"
}
