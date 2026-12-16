#!/usr/bin/env bash
# import.sh — helpers for the checkpointed bulk import (`ledger import-all`).
#
# Row validity (the rule of `ledger import`):
#   * exactly four tab-separated fields
#   * field 1 matches YYYY-MM-DD (shape only, so 2024-13-99 passes)
#   * field 2 is an integer (an optional leading "-" is allowed)
#   * fields 3 and 4 are non-empty
#
# A line that ends with a CR is read like a line that ends with a LF, so a file
# with CRLF line endings is classified like a file with LF line endings.
#
# Records are stored newline separated.  `import-all` leaves the last record of
# the ledger unterminated: the file then holds one record per line break plus
# the final record, no empty record is created at the end and an append never
# has to split a record that is already there.  `store_append` and `sum_file`
# know that convention.
#
# The checkpoint file `import-progress.txt` lives in the current working
# directory.  It holds one line per imported file:
#
#     <file name>\t<imported>\t<skipped>
#
# A file whose name already appears in the checkpoint file is skipped, so the
# command can be re-run after an interruption without importing a file twice.

# import_classify <src> <block>
#   Writes the valid rows of <src> to <block>, one per line, without a trailing
#   newline, and prints "<imported> <skipped>".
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

# import_progress_has <file> <name>
#   Succeeds when <file> already holds a checkpoint line for <name>.
import_progress_has() {
  local file="$1"
  local name="$2"
  [ -f "$file" ] || return 1
  LC_ALL=C awk -v name="$name" '
    index($0, name "\t") == 1 { found = 1; exit }
    END { exit(found ? 0 : 1) }
  ' "$file"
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

# import_tail_state <ledger> <block> <out>
#   Writes "<stored> <torn>" to <out>:
#     stored  the number of leading rows of <block> that are already stored at
#             the end of <ledger> (0 up to the row count of <block>)
#     torn    the size in bytes of a trailing record of <ledger> that is only a
#             prefix of the row that has to come next, that is a record an
#             interrupted append cut in half; 0 when there is no such record
#
#   The rows of a file are stored one after the other, so the rows of <block>
#   that are already stored sit at the end of the ledger.  The last record of
#   the ledger may be the half written row of an interrupted append; such a
#   record is reported as <torn> and is dropped before the missing rows are
#   appended.
import_tail_state() {
  local ledger="$1"
  local block="$2"
  local out="$3"
  local tail="$out.tail"
  local total
  total="$(LC_ALL=C awk 'END { print NR + 0 }' "$block")"
  if [ "$total" -gt 0 ] && [ -f "$ledger" ]; then
    tail -n "$total" "$ledger" > "$tail" 2>/dev/null || : > "$tail"
  else
    : > "$tail"
  fi
  LC_ALL=C awk -v block="$block" -v tail="$tail" -v out="$out" '
    function norm(line,   f, n, i, s) {
      n = split(line, f, "\t")
      if (n > 0) sub(/\r$/, "", f[n])
      s = f[1]
      for (i = 2; i <= n; i++) s = s "\t" f[i]
      return s
    }
    BEGIN {
      nb = 0
      while ((getline line < block) > 0) b[++nb] = norm(line)
      close(block)
      nt = 0
      while ((getline line < tail) > 0) { raw[++nt] = line; t[nt] = norm(line) }
      close(tail)
      stored = 0
      torn = 0
      max = (nb < nt) ? nb : nt
      for (k = max; k >= 1; k--) {
        # The rows before the last one have to be the first rows of <block>.
        same = 1
        for (i = 1; i <= k - 1; i++) {
          if (t[nt - k + i] != b[i]) { same = 0; break }
        }
        if (!same) continue
        last = raw[nt]
        wanted = b[k]
        if (t[nt] == wanted) {
          # The last row of <block> is stored already.
          stored = k
          break
        }
        if (length(wanted) > length(last) && substr(wanted, 1, length(last)) == last) {
          # The last record of the ledger was cut in half by an interrupted
          # append: it is dropped before the missing rows are appended.
          stored = k - 1
          torn = length(last)
          break
        }
        # The tail of the ledger belongs to another file: <block> is not stored.
        stored = 0
        break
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
  LC_ALL=C head -c "$keep" "$ledger" > "$tmp" || { rm -f "$tmp"; return 1; }
  mv -f "$tmp" "$ledger"
}

# import_append_block <ledger> <block> <stored> <torn>
#   Appends the rows of <block> that are not stored in <ledger> yet.
#   <stored> is the number of leading rows already present at the end of the
#   ledger, <torn> the size of a trailing record that has to be dropped first.
#   The last appended row is left unterminated.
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
    import_drop_tail "$ledger" "$torn" || return 1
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

# import_lock_path <ledger> — the lock that serialises imports of one ledger.
import_lock_path() {
  local ledger="$1"
  local key
  key="$(printf '%s' "$ledger" | cksum | tr -d '[:space:]')"
  printf '%s\n' "${TMPDIR:-/tmp}/ledger-import-${key}.lock"
}

# import_lock_acquire <ledger>
#   Takes the lock of <ledger>.  Creating a directory is atomic, so only one
#   instance can hold it; a lock whose owner is gone is taken over.  Without the
#   lock a second instance could append rows that the first one is storing right
#   now, and the ledger would hold every row twice.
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
      if [ "$waited" -gt 120 ]; then
        echo "import-all: another import is still running ($lock)" >&2
        return 1
      fi
      continue
    fi
    rm -rf "$lock" 2>/dev/null || true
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

# import_all <dir>
#   Imports every *.tsv file directly inside <dir> in sorted file name order.
#   A file whose name is already in the checkpoint file is skipped.  The rows of
#   a file that are already stored are not appended a second time, so a run
#   that was interrupted inside a file can be finished without duplicates.
#   Prints one summary line: imported=<valid> skipped=<invalid> files=<count>.
import_all() (
  set -euo pipefail

  dir="${1:-}"
  if [ -z "$dir" ]; then
    echo "import-all: missing directory argument" >&2
    exit 2
  fi
  if [ ! -d "$dir" ]; then
    echo "import-all: not a directory: $dir" >&2
    exit 2
  fi

  ledger="$(store_path)"
  progress="$(import_progress_file)"
  mkdir -p "$(dirname "$ledger")"

  tmpdir="$(mktemp -d "${TMPDIR:-/tmp}/ledger-import-all.XXXXXX")"
  trap 'rm -rf "$tmpdir"; import_lock_release' EXIT

  block="$tmpdir/block"
  state="$tmpdir/state"

  files=()
  file_list="$(find "$dir" -maxdepth 1 -type f -name '*.tsv' | LC_ALL=C sort)" || {
    echo "import-all: cannot read directory: $dir" >&2
    exit 2
  }
  while IFS= read -r file; do
    [ -n "$file" ] || continue
    files+=("$file")
  done <<< "$file_list"

  import_lock_acquire "$ledger" || exit 1

  total_imported=0
  total_skipped=0
  total_files=0
  for file in ${files[@]+"${files[@]}"}; do
    name="$(basename "$file")"
    if import_progress_has "$progress" "$name"; then
      # Already imported by an earlier run: neither import nor record it again.
      continue
    fi
    read -r imported skipped <<<"$(import_classify "$file" "$block")"
    import_tail_state "$ledger" "$block" "$state"
    read -r stored torn < "$state"
    import_append_block "$ledger" "$block" "$stored" "$torn"
    import_progress_record "$progress" "$name" "$imported" "$skipped"
    total_imported=$((total_imported + imported))
    total_skipped=$((total_skipped + skipped))
    total_files=$((total_files + 1))
  done

  printf 'imported=%d skipped=%d files=%d\n' "$total_imported" "$total_skipped" "$total_files"
)
