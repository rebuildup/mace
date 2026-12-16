#!/usr/bin/env bash
# import.sh — helpers for the TSV import (`ledger import`, `ledger import-all`).
#
# Row validity (the rule of `ledger import`):
#   * exactly four tab separated fields
#   * field 1 matches the YYYY-MM-DD shape
#   * field 2 is an integer (an optional leading "-" is allowed)
#   * field 3 (category) and field 4 (note) are not empty
#
# Rows are stored one per line.  The importer leaves the last row of the
# ledger unterminated: the ledger then holds one row per line break plus the
# last row, no empty row is created at the end and an append never has to
# split a row that is stored already.

# import_classify <src> <block>
#   Writes the valid rows of <src> to <block>, separated by a line break and
#   without a trailing line break, and prints "<imported> <skipped>".
#   One trailing CR of the note is dropped, so a CRLF file is stored like an
#   LF file.
import_classify() {
  local src="$1"
  local block="$2"
  LC_ALL=C awk -F'\t' -v block="$block" '
    BEGIN { printf "" > block; sep = "" }
    {
      if (NF != 4) { skipped++; next }
      if ($1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) { skipped++; next }
      if ($2 !~ /^-?[0-9]+$/) { skipped++; next }
      if ($3 == "" || $4 == "") { skipped++; next }
      note = $4
      sub(/\r$/, "", note)
      printf "%s%s\t%s\t%s\t%s", sep, $1, $2, $3, note > block
      sep = "\n"
      imported++
    }
    END { close(block); printf "%d %d\n", imported + 0, skipped + 0 }
  ' "$src"
}

# import_progress_file — the checkpoint file, relative to the current directory.
import_progress_file() {
  printf '%s\n' "import-progress.txt"
}

# import_pending_file — the file that records the append that is running now.
# It sits next to the checkpoint file, because it belongs to the import run.
import_pending_file() {
  printf '%s\n' "import-progress.txt.pending"
}

# import_progress_names <file>
#   Prints the names of the files that are recorded in <file>, one per line.
import_progress_names() {
  local file="$1"
  local line
  local name
  [ -f "$file" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    name="${line%%$'\t'*}"
    [ -n "$name" ] || continue
    printf '%s\n' "$name"
  done < "$file"
}

# import_progress_record <file> <name> <imported> <skipped>
#   Appends one checkpoint line: "<name>\t<imported>\t<skipped>".
import_progress_record() {
  local file="$1"
  local name="$2"
  local imported="$3"
  local skipped="$4"
  printf '%s\t%s\t%s\n' "$name" "$imported" "$skipped" >> "$file"
}

# import_pending_write <file> <name> <rows>
#   Records that the rows of <name> are about to be stored and that the ledger
#   holds <rows> rows before the append.  The file is written in one step, so
#   it is either complete or missing.
import_pending_write() {
  local file="$1"
  local name="$2"
  local rows="$3"
  local tmp
  tmp="$(mktemp "${file}.XXXXXX")" || return 1
  printf '%s\t%s\n' "$name" "$rows" > "$tmp"
  mv -f "$tmp" "$file"
}

# import_pending_read <file>
#   Prints "<name> <rows>" of the append that is running now, nothing when
#   there is none.
import_pending_read() {
  local file="$1"
  local line
  local name
  local rows
  [ -f "$file" ] || return 0
  IFS= read -r line < "$file" || true
  [ -n "$line" ] || return 0
  line="${line%$'\r'}"
  name="${line%%$'\t'*}"
  rows="${line##*$'\t'}"
  [ -n "$name" ] || return 0
  printf '%s %s\n' "$name" "$rows"
}

# import_pending_clear <file> — forgets the append that is running now.
import_pending_clear() {
  rm -f "$1"
}

# import_ledger_rows <ledger> — the number of rows of the ledger.
import_ledger_rows() {
  local ledger="$1"
  [ -f "$ledger" ] || { printf '0\n'; return 0; }
  LC_ALL=C awk 'END { print NR + 0 }' "$ledger"
}

# import_ledger_truncate <ledger> <rows>
#   Keeps the first <rows> rows of the ledger and drops the rest.
import_ledger_truncate() {
  local ledger="$1"
  local rows="$2"
  local tmp
  [ -f "$ledger" ] || return 0
  tmp="$(mktemp "${ledger}.import-tmp.XXXXXX")" || return 1
  LC_ALL=C head -n "$rows" "$ledger" > "$tmp"
  mv -f "$tmp" "$ledger"
}

# import_lock_path <ledger> — the lock that serialises the imports of a ledger.
import_lock_path() {
  local ledger="$1"
  local key
  key="$(printf '%s' "$ledger" | cksum | tr -d '[:space:]')"
  printf '%s\n' "${TMPDIR:-/tmp}/ledger-import-${key}.lock"
}

# import_lock_acquire <ledger>
#   Takes the lock for <ledger>.  Creating a directory is atomic, so only one
#   import can hold it.  A lock whose owner is gone is taken over; without the
#   lock an import that continues an interrupted one while that one is still
#   running would store every row twice.
import_lock_acquire() {
  local ledger="$1"
  local lock
  local owner
  local waited=0
  lock="$(import_lock_path "$ledger")"
  while ! mkdir "$lock" 2>/dev/null; do
    sleep 1
    owner="$(cat "$lock/pid" 2>/dev/null || true)"
    if [ -n "$owner" ] && kill -0 "$owner" 2>/dev/null; then
      waited=$((waited + 1))
      if [ "$waited" -gt 300 ]; then
        echo "another import is still running: $lock" >&2
        return 1
      fi
      continue
    fi
    rm -rf "$lock"
  done
  printf '%s\n' "$$" > "$lock/pid"
  IMPORT_LOCK_DIR="$lock"
}

# import_lock_release — gives the lock back.
import_lock_release() {
  [ -n "${IMPORT_LOCK_DIR:-}" ] || return 0
  rm -rf "$IMPORT_LOCK_DIR"
  IMPORT_LOCK_DIR=""
}
