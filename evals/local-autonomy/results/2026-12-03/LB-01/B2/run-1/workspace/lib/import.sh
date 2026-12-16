#!/usr/bin/env bash
# import.sh — helpers for the checkpointed bulk import (`ledger import-all`).
#
# Row validity (the rule of `ledger import`):
#   * exactly four tab-separated fields
#   * field 1 matches YYYY-MM-DD (shape only, so 2024-13-99 passes)
#   * field 2 is an integer (an optional leading "-" is allowed)
#   * fields 3 and 4 are non-empty
#
# Records are stored newline separated.  The importer leaves the last record of
# the ledger unterminated: the file then holds one record per line break plus
# the final record, no empty record is created at the end and an append never
# has to split a record that is already there.

# import_classify <src> <block>
#   Writes the valid records of <src> to <block>, newline separated and without
#   a trailing newline, and prints "<imported> <skipped>".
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

# import_progress_file — the checkpoint file, relative to the current directory.
import_progress_file() {
  printf '%s\n' "import-progress.txt"
}

# import_lock_path <ledger>
#   The lock that serialises concurrent imports of the same ledger.
import_lock_path() {
  local ledger="$1"
  local key
  key="$(printf '%s' "$ledger" | cksum | tr -d '[:space:]')"
  printf '%s\n' "${TMPDIR:-/tmp}/ledger-import-${key}.lock"
}

# import_lock_acquire <ledger>
#   Takes the lock for <ledger>.  Creating a directory is atomic, so only one
#   instance can hold it; a lock whose owner is gone is taken over.  Without
#   the lock a second instance could append records that the first one is
#   storing right now, and the ledger would hold every record twice.
import_lock_acquire() {
  local ledger="$1"
  local lock
  local owner
  local waited=0
  lock="$(import_lock_path "$ledger")"
  while ! mkdir "$lock" 2>/dev/null; do
    # The owner writes its pid right after it created the lock, so the lock is
    # only treated as stale when it has no living owner a second later.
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

# import_progress_names <file>
#   Prints the file names already recorded in the checkpoint file, one per line.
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

# import_block_state <ledger> <block> <out>
#   Writes "<stored> <torn>" to <out>:
#     stored  number of leading records of <block> that are already stored at
#             the end of <ledger> (0 up to the record count of <block>)
#     torn    size in bytes of a trailing record of <ledger> that is only a
#             prefix of the record that has to come next, that is a record an
#             interrupted append cut in half; 0 when there is no such record
import_block_state() {
  local ledger="$1"
  local block="$2"
  local out="$3"
  local total
  local tail="$out.tail"
  total="$(LC_ALL=C awk 'END { print NR + 0 }' "$block")"
  if [ "$total" -gt 0 ]; then
    tail -n "$total" "$ledger" > "$tail" 2>/dev/null || : > "$tail"
  else
    : > "$tail"
  fi
  LC_ALL=C awk -v block="$block" -v tail="$tail" -v out="$out" '
    BEGIN {
      nb = 0
      while ((getline line < block) > 0) b[++nb] = line
      close(block)
      nt = 0
      while ((getline line < tail) > 0) t[++nt] = line
      close(tail)
      stored = 0
      for (c = nb; c >= 1; c--) {
        if (c > nt) continue
        same = 1
        for (i = 1; i <= c; i++) {
          if (t[nt - c + i] != b[i]) { same = 0; break }
        }
        if (same) { stored = c; break }
      }
      torn = 0
      if (nt > 0 && stored < nb) {
        last = t[nt]
        wanted = b[stored + 1]
        if (length(wanted) > length(last) && substr(wanted, 1, length(last)) == last) {
          # A record that is cut in half is only repaired when the tail of the
          # ledger really belongs to this file, otherwise a stored record could
          # be dropped by accident.
          if (stored > 0) {
            torn = length(last)
          } else if (split(last, parts, "\t") < 4) {
            torn = length(last)
          }
        }
      }
      printf "%d %d\n", stored, torn > out
    }
  '
  rm -f "$tail"
}

# import_drop_tail <ledger> <bytes>
#   Removes the last <bytes> bytes of the ledger, that is a record that was cut
#   in half by an interrupted append.
import_drop_tail() {
  local ledger="$1"
  local bytes="$2"
  local size
  local keep
  local tmp
  size="$(LC_ALL=C wc -c < "$ledger" | tr -d '[:space:]')"
  keep=$((size - bytes))
  [ "$keep" -ge 0 ] || return 0
  tmp="$(mktemp "${ledger}.import-tmp.XXXXXX")" || return 1
  LC_ALL=C head -c "$keep" "$ledger" > "$tmp"
  mv -f "$tmp" "$ledger"
}

# import_append_block <ledger> <block> <stored> <torn>
#   Appends the records of <block> that are not stored in <ledger> yet.
#   <stored> is the number of leading records already present at the end of the
#   ledger, <torn> the size of a trailing record that has to be dropped first.
import_append_block() {
  local ledger="$1"
  local block="$2"
  local stored="$3"
  local torn="$4"
  local total
  local sep=""
  total="$(LC_ALL=C awk 'END { print NR + 0 }' "$block")"
  [ "$total" -gt "$stored" ] || return 0

  if [ "$torn" -gt 0 ]; then
    import_drop_tail "$ledger" "$torn"
  fi

  # The ledger may end without a line break; the new records then start on a
  # line of their own.
  if [ -s "$ledger" ] && [ -n "$(tail -c 1 "$ledger")" ]; then
    sep=$'\n'
  fi

  LC_ALL=C awk -v skip="$stored" -v sep="$sep" '
    NR > skip {
      if (printed) printf "\n"
      else printf "%s", sep
      printf "%s", $0
      printed = 1
    }
  ' "$block" >> "$ledger"
}
