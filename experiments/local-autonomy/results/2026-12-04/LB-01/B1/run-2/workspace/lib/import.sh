#!/usr/bin/env bash
# import.sh — helpers for the checkpointed bulk import (`ledger import-all`).
#
# A row is valid when it has exactly four tab separated fields, the date has
# the YYYY-MM-DD shape (the shape only, so 2024-13-99 passes), the amount is an
# integer and the category and the note are not empty.  Invalid rows are
# skipped, they are never stored.
#
# The records of a ledger are separated by a line break and the last record is
# not terminated by one: the file then holds one record per line break plus the
# final record, no empty record is created at the end and an append never has to
# split a record that is already there.

# import_classify <src> <block>
#   Writes the valid records of <src> to <block>, separated by a line break and
#   without a trailing one, and prints "<imported> <skipped>".
import_classify() {
  local src="$1"
  local block="$2"
  LC_ALL=C awk -F '\t' -v block="$block" '
    BEGIN { printf "" > block; sep = "" }
    {
      # A file with CRLF line endings ends every record with a CR.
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

# import_progress_names <file>
#   Prints the names already recorded in the checkpoint file, one per line.
import_progress_names() {
  local file="$1"
  local line
  [ -f "$file" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    line="${line%%$'\t'*}"
    [ -n "$line" ] || continue
    printf '%s\n' "$line"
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
#             the end of <ledger>
#     torn    size in bytes of a trailing record of <ledger> that is only the
#             beginning of the record that has to come next, that is a record an
#             interrupted append cut in half; 0 when there is no such record
import_block_state() {
  local ledger="$1"
  local block="$2"
  local out="$3"
  local total
  local tail="$out.tail"
  local terminated=1

  total="$(LC_ALL=C awk 'END { print NR + 0 }' "$block")"
  if [ "$total" -gt 0 ]; then
    tail -n "$total" "$ledger" > "$tail" 2>/dev/null || : > "$tail"
  else
    : > "$tail"
  fi

  # The last record of a ledger has no line break, so it may still be complete
  # or it may be a record an interrupted append cut in half.
  terminated="$(store_terminated "$ledger")"

  LC_ALL=C awk -v block="$block" -v tail="$tail" -v out="$out" -v terminated="$terminated" '
    # same <complete> <k> — are the last k complete records the first k records
    # of the block?
    function same(complete, k,   i) {
      for (i = 1; i <= k; i++) {
        if (t[complete - k + i] != b[i]) return 0
      }
      return 1
    }
    BEGIN {
      nb = 0
      while ((getline line < block) > 0) b[++nb] = line
      close(block)
    }
    { t[++nt] = $0 }
    END {
      c = terminated ? nt : nt - 1
      u = terminated ? "" : t[nt]
      stored = 0
      torn = 0

      if (terminated) {
        # The ledger ends with a line break, so all of its records are complete.
        for (k = (nb < c ? nb : c); k >= 1; k--) {
          if (same(c, k)) { stored = k; break }
        }
      } else {
        # The last record of the ledger has no line break: it is either the
        # k-th record of the file or the beginning of the record that follows
        # it, a record an interrupted append cut in half.
        for (k = (nb < c + 1 ? nb : c + 1); k >= 1; k--) {
          if (u == b[k] && (k == 1 || same(c, k - 1))) { stored = k; break }
          if (k <= nb - 1 && k <= c && same(c, k) &&
              length(u) < length(b[k + 1]) && substr(b[k + 1], 1, length(u)) == u) {
            stored = k
            torn = length(u)
            break
          }
        }
        if (stored == 0 && torn == 0 && nb > 0) {
          # The last record is the beginning of the first record of the file.
          # It is only dropped when it cannot be a complete record itself.
          nfields = split(u, parts, "\t")
          if (nfields < 4 && length(u) < length(b[1]) && substr(b[1], 1, length(u)) == u) {
            torn = length(u)
          }
        }
      }
      printf "%d %d\n", stored, torn > out
    }
  ' "$tail"
  rm -f "$tail"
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
  total="$(LC_ALL=C awk 'END { print NR + 0 }' "$block")"

  if [ "$torn" -gt 0 ]; then
    store_drop_tail "$ledger" "$torn"
  fi
  [ "$total" -gt "$stored" ] || return 0

  store_append_records "$ledger" "$block" "$stored"
}

# import_lock_path <key>
#   The lock that serialises the imports of one ledger and checkpoint file.
import_lock_path() {
  local key
  key="$(printf '%s' "$1" | cksum | tr -d '[:space:]')"
  printf '%s\n' "${TMPDIR:-/tmp}/ledger-import-${key}.lock"
}

# import_lock_acquire <key>
#   Takes the lock for <key>.  Creating a directory is atomic, so only one
#   instance can hold it; a lock whose owner is gone is taken over.  Without
#   the lock a second instance could store the records of the file both
#   instances are working on, and the ledger would hold every record twice.
import_lock_acquire() {
  local lock
  local owner
  local waited=0
  lock="$(import_lock_path "$1")"
  mkdir -p "$(dirname "$lock")" 2>/dev/null || true
  if [ ! -d "$(dirname "$lock")" ]; then
    # The lock cannot be placed: the import runs without it.
    return 0
  fi
  while ! mkdir "$lock" 2>/dev/null; do
    # The owner writes its pid right after it created the lock, so the lock is
    # only treated as stale when it has no living owner a second later.
    sleep 1
    owner="$(cat "$lock/pid" 2>/dev/null || true)"
    if [ -n "$owner" ] && kill -0 "$owner" 2>/dev/null; then
      waited=$((waited + 1))
      if [ "$waited" -ge 120 ]; then
        echo "import: another import is still running: $lock" >&2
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
