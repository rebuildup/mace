#!/usr/bin/env bash
# import.sh — helpers for the checkpointed bulk import (`ledger import-all`).

# A row is valid when it holds exactly four tab separated fields, a date of the
# shape YYYY-MM-DD, an integer amount and a non-empty category and note.  One
# trailing CR is dropped before a row is classified, so a file with CRLF line
# endings is classified like a file with LF line endings.
#
# The checkpoint file `import-progress.txt` lives in the current working
# directory and holds one line per imported file:
#
#     <file name>\t<imported>\t<skipped>
#
# A file whose name is already in the checkpoint file is skipped, so the command
# can be re-run after an interruption without importing a file twice.
#
# The journal file `import-progress.pending` names the file that is appended
# right now together with the size of the ledger before that append.  When the
# command starts and the journal names a file that is not in the checkpoint
# file, the append of that file was interrupted: the ledger is cut back to the
# recorded size and the file is imported again.
#
# The imported rows are stored newline separated and the last stored record is
# left without a line break, so a ledger holds one record per line break plus
# one final record.  `store_append` and `sum_file` know that convention.

# import_progress_file — the checkpoint file in the current working directory.
import_progress_file() {
  printf '%s\n' "${PWD}/import-progress.txt"
}

# import_journal_file — the journal file in the current working directory.
import_journal_file() {
  printf '%s\n' "${PWD}/import-progress.pending"
}

# import_progress_has <file> <name>
#   Succeeds when <file> already holds a checkpoint line for <name>.
import_progress_has() {
  local file="$1"
  local name="$2"
  local line
  [ -f "$file" ] || return 1
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    if [ "${line%%$'\t'*}" = "$name" ]; then
      return 0
    fi
  done < "$file"
  return 1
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

# import_classify <src> <block>
#   Writes the valid rows of <src> to <block>, newline separated and without a
#   trailing newline, and prints "<imported> <skipped>".
import_classify() {
  local src="$1"
  local block="$2"
  LC_ALL=C awk -F '\t' -v block="$block" '
    BEGIN { printf "" > block; sep = "" }
    {
      if (NF > 0) sub(/\r$/, "", $NF)
      if (NF != 4) { skipped++; next }
      if ($1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) { skipped++; next }
      if ($2 !~ /^-?[0-9]+$/) { skipped++; next }
      if ($3 == "" || $4 == "") { skipped++; next }
      printf "%s%s\t%s\t%s\t%s", sep, $1, $2, $3, $4 > block
      sep = "\n"
      imported++
    }
    END { close(block); printf "%d %d\n", imported + 0, skipped + 0 }
  ' "$src"
}

# import_ledger_size <ledger> — the size of the ledger in bytes.
import_ledger_size() {
  local size
  size="$(LC_ALL=C wc -c < "$1" 2>/dev/null || printf '0')"
  size="${size//[!0-9]/}"
  printf '%s\n' "${size:-0}"
}

# import_truncate <ledger> <size>
#   Cuts the ledger back to <size> bytes.
import_truncate() {
  local ledger="$1"
  local size="$2"
  local tmp
  tmp="$(mktemp "${ledger}.import-tmp.XXXXXX")" || return 1
  if ! LC_ALL=C head -c "$size" "$ledger" > "$tmp"; then
    rm -f "$tmp"
    return 1
  fi
  mv -f "$tmp" "$ledger"
}

# import_append_block <ledger> <block>
#   Appends the rows of <block> to the ledger.  The rows keep their own date,
#   amount, category and note.
import_append_block() {
  local ledger="$1"
  local block="$2"
  [ -s "$block" ] || return 0
  mkdir -p "$(dirname "$ledger")"
  # The ledger may end with a record that has no line break; the new records
  # then start on a line of their own.
  if [ -s "$ledger" ] && [ -n "$(tail -c 1 "$ledger")" ]; then
    printf '\n' >> "$ledger"
  fi
  cat "$block" >> "$ledger"
}

# import_journal_write <journal> <name> <size>
#   Records the file that is appended right now and the size of the ledger
#   before that append.  The journal is written with a temporary file and moved
#   into place, so it is never half written.
import_journal_write() {
  local journal="$1"
  local name="$2"
  local size="$3"
  local tmp="${journal}.tmp.$$"
  printf '%s\t%s\n' "$name" "$size" > "$tmp" || return 1
  mv -f "$tmp" "$journal"
}

# import_journal_read <journal>
#   Prints "<name>\t<size>" of the journalled file, fails when there is no
#   usable journal.
import_journal_read() {
  local journal="$1"
  local line
  local name
  local size
  [ -f "$journal" ] || return 1
  IFS= read -r line < "$journal" || true
  [ -n "$line" ] || return 1
  line="${line%$'\r'}"
  name="${line%%$'\t'*}"
  size="${line#*$'\t'}"
  case "$size" in
    '' | *[!0-9]*) return 1 ;;
  esac
  printf '%s\t%s\n' "$name" "$size"
}

# import_journal_clear <journal> — gives the journal back.
import_journal_clear() {
  rm -f "$1"
}
