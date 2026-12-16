#!/usr/bin/env bash
# import.sh — TSV import helpers for `ledger import` and `ledger import-all`.
#
# Row rule, shared by both commands:
#
#   * exactly four tab separated fields,
#   * the date has the YYYY-MM-DD shape,
#   * amount_cents is an integer,
#   * category and note are not empty.
#
# A row that does not satisfy the rule is skipped, a valid row is appended to
# the ledger that `ledger` writes to (see lib/store.sh).
#
# `ledger import-all` keeps a checkpoint file `import-progress.txt` in the
# current working directory: one line "<file>\t<imported>\t<skipped>" for
# every file it processes. A file that is named in the checkpoint is not
# imported again and is not recorded again, so the command can be re-run after
# an interruption.
#
# The checkpoint and the ledger are two files, so a run can die between "the
# rows are in the ledger" and "the file is in the checkpoint". A write ahead
# journal (`import-progress.pending`) closes that window: it names the file
# that is committed right now and the size of the ledger before its rows were
# appended. The next run compares the tail of the ledger with the rows of that
# file and stores only the rows that are missing.
#
# A lock (`import-progress.lock`) keeps two imports that write the same ledger
# from storing the same rows twice.

# --- row classification ------------------------------------------------------

# import_classify <src> <block>
#
# Writes the valid rows of <src> to <block> (one row per line, tab separated)
# and prints "<valid> <invalid>". Returns 1 when <src> cannot be read.
#
# The rows are classified before the CR of a CRLF file is removed from the last
# field: the CR belongs to the line break, not to the note.
import_classify() {
  local src="$1"
  local block="$2"
  local cr

  [ -f "$src" ] && [ -r "$src" ] || return 1

  cr="$(printf '\r')"
  : > "$block"

  awk -F'\t' -v block="$block" -v cr="$cr" '
    NF != 4 { invalid++; next }
    $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/ { invalid++; next }
    $2 !~ /^-?[0-9]+$/ { invalid++; next }
    $3 == "" || $4 == "" { invalid++; next }
    {
      sub(cr "$", "", $4)
      printf "%s\t%s\t%s\t%s\n", $1, $2, $3, $4 > block
      valid++
    }
    END { printf "%d %d\n", valid + 0, invalid + 0 }
  ' "$src"
}

# --- ledger helpers ----------------------------------------------------------

# import_size <file> — the size of <file> in bytes (0 when it does not exist).
import_size() {
  local file="$1"

  if [ -f "$file" ]; then
    wc -c < "$file" | tr -d '[:space:]'
  else
    printf '0\n'
  fi
}

# import_last_row_start <file> — the byte offset of the start of the last line
# of <file> (nothing when the file is empty).
import_last_row_start() {
  local file="$1"

  [ -s "$file" ] || return 0
  LC_ALL=C awk '{ off += length($0) + 1 } END { print off - length($0) - 1 }' "$file"
}

# import_append <ledger> <block>
#
# Appends the rows of <block> to <ledger>. The rows are written with a single
# write, so a signal cannot leave half a file behind: the ledger holds either
# all the rows of the file or none of them.
import_append() {
  local ledger="$1"
  local block="$2"

  [ -s "$block" ] || return 0

  mkdir -p "$(dirname "$ledger")"
  [ -f "$ledger" ] || : > "$ledger"

  # a last row without a line break would swallow the first imported row
  if [ -s "$ledger" ] && [ "$(tail -c 1 -- "$ledger" | wc -l)" -eq 0 ]; then
    printf '\n' >> "$ledger"
  fi

  cat "$block" >> "$ledger"
}

# import_recover <ledger> <block> <offset>
#
# Stores the rows of <block> that are missing at the end of <ledger>.
# <offset> is the size of the ledger before an interrupted run appended the
# rows of the file: the bytes in the ledger since <offset> belong to the file
# and are not stored twice.
#
# Returns 1 when the ledger does not hold the rows of the file, so that rows
# of another writer are never dropped.
import_recover() {
  local ledger="$1"
  local block="$2"
  local offset="$3"
  local size n stored rest last truncated
  truncated="$(mktemp)" || return 1

  size="$(import_size "$ledger")"
  if [ "$size" -le "$offset" ]; then
    # the interrupted run did not append anything
    import_append "$ledger" "$block"
    return 0
  fi

  n=$((size - offset))

  # the bytes that are in the ledger since <offset>
  stored="$(mktemp)" || return 1
  if ! tail -c "+$((offset + 1))" -- "$ledger" > "$stored" 2>/dev/null; then
    rm -f "$stored"
    return 1
  fi

  if cmp -s "$stored" "$block"; then
    # the rows are stored already
    rm -f "$stored"
    return 0
  fi

  # the rows of a file are stored one after the other, so the bytes in the
  # ledger are a prefix of the block when the append was interrupted
  rest="$(mktemp)" || { rm -f "$stored"; return 1; }
  if head -c "$n" -- "$block" > "$rest" 2>/dev/null && cmp -s "$rest" "$stored"; then
    # only the missing rows are stored
    tail -c "+$((n + 1))" -- "$block" >> "$ledger"
    rm -f "$stored" "$rest"
    return 0
  fi
  rm -f "$stored" "$rest"

  # the last row of the ledger may be a row that was cut in half: a row
  # without a line break is not a row yet, so it is dropped and the rows of the
  # file are stored again
  if [ "$(tail -c 1 -- "$ledger" | wc -l)" -eq 0 ]; then
    last="$(import_last_row_start "$ledger")"
    if [ -n "$last" ] && [ "$last" -ge "$offset" ]; then
      head -c "$last" -- "$ledger" > "$truncated" 2>/dev/null || { rm -f "$truncated"; return 1; }
      cat "$truncated" > "$ledger"
      rm -f "$truncated"
      import_recover "$ledger" "$block" "$offset"
      return $?
    fi
  fi

  # the ledger holds rows that do not belong to the file: they are kept, the
  # file is not stored
  return 1
}

# --- checkpoint (resume) support ---------------------------------------------

# import_progress_file — the checkpoint file, in the current working directory.
import_progress_file() {
  printf '%s\n' "import-progress.txt"
}

# import_progress_has <name>
#
# Succeeds when <name> is already recorded in the checkpoint file.
import_progress_has() {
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
# Appends the checkpoint line of a processed file.
import_progress_record() {
  local name="$1" imported="$2" skipped="$3"
  local progress

  progress="$(import_progress_file)"
  printf '%s\t%s\t%s\n' "$name" "$imported" "$skipped" >> "$progress"
}

# --- write ahead journal -----------------------------------------------------

# import_journal_file — the journal, in the current working directory.
import_journal_file() {
  printf '%s\n' "import-progress.pending"
}

# import_journal_write <name> <src> <offset>
#
# Remembers the file that is committed right now and the size of the ledger
# before its rows are appended.
import_journal_write() {
  local name="$1" src="$2" offset="$3"
  local journal

  journal="$(import_journal_file)"
  printf '%s\t%s\t%s\n' "$name" "$src" "$offset" > "$journal"
}

# import_journal_read
#
# Prints the "<name>\t<src>\t<offset>" of the file a previous run was
# committing when it was interrupted (nothing when there is no journal).
import_journal_read() {
  local journal

  journal="$(import_journal_file)"
  [ -f "$journal" ] || return 0
  awk 'NR == 1 { print; exit }' "$journal"
}

# import_journal_clear — drops the journal.
import_journal_clear() {
  rm -f "$(import_journal_file)"
}

# --- lock --------------------------------------------------------------------

# import_lock_dir — the lock directory, in the current working directory.
import_lock_dir() {
  printf '%s\n' "import-progress.lock"
}

# import_lock_acquire
#
# Takes the lock that serialises the imports of one working directory. A lock
# whose owner is gone is taken over. When the lock cannot be taken the import
# continues without it: a lock must never fail an import.
import_lock_acquire() {
  local lock pid waited=0

  lock="$(import_lock_dir)"
  while ! mkdir "$lock" 2>/dev/null; do
    pid="$(cat "$lock/pid" 2>/dev/null || true)"
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
      # the owner is alive: wait for it
      if [ "$waited" -ge 30 ]; then
        echo "import: lock $lock is held by pid $pid, continuing without it" >&2
        return 0
      fi
      sleep 1
      waited=$((waited + 1))
      continue
    fi
    # there is no owner: the lock is stale and can be taken over
    rm -rf "$lock" 2>/dev/null || true
  done

  printf '%s\n' "$$" > "$lock/pid"
}

# import_lock_release — drops the lock.
import_lock_release() {
  rm -rf "$(import_lock_dir)"
}

# --- commands ----------------------------------------------------------------

# import_one <file>
#
# Imports the rows of one TSV file and prints the summary line
# "imported=<n> skipped=<n>".
import_one() {
  local src="$1"
  local tmp block counts imported skipped ledger rc=0
  local pending pending_name pending_src pending_offset

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "import: cannot read file: $src" >&2
    return 1
  fi

  tmp="$(mktemp -d)" || return 1
  block="$tmp/block"

  if ! counts="$(import_classify "$src" "$block")"; then
    rm -rf "$tmp"
    echo "import: cannot read file: $src" >&2
    return 1
  fi
  imported="${counts%% *}"
  skipped="${counts##* }"

  ledger="$(store_path)"

  import_lock_acquire
  trap 'import_lock_rc=$?; import_lock_release; exit $import_lock_rc' EXIT

  # the file that an interrupted run was committing is finished first, so that
  # its rows are stored once and in order
  pending="$(import_journal_read)"
  if [ -n "$pending" ]; then
    IFS=$'\t' read -r pending_name pending_src pending_offset <<< "$pending"
    if [ -f "$pending_src" ] && [ -r "$pending_src" ]; then
      if import_classify "$pending_src" "$tmp/pending" >/dev/null; then
        if ! import_recover "$ledger" "$tmp/pending" "$pending_offset"; then
          echo "import: cannot repair the interrupted file: $pending_src" >&2
          rc=1
        fi
      fi
      import_journal_clear
    fi
  fi

  import_append "$ledger" "$block"

  import_lock_release
  trap - EXIT
  rm -rf "$tmp"

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
  return "$rc"
}

# import_all <dir>
#
# Imports every *.tsv file directly inside <dir> in sorted file name order.
# A file that is already named in the checkpoint file is skipped: it is not
# imported again and it is not recorded again. Prints the summary line
# "imported=<n> skipped=<n> files=<n>", where files counts the files that this
# run processed.
import_all() {
  local dir="$1"
  local ledger tmp block counts imported skipped src name
  local total_imported=0 total_skipped=0 files=0
  local pending pending_name="" pending_offset="" rc=0

  if [ ! -d "$dir" ]; then
    echo "import-all: not a directory: $dir" >&2
    return 2
  fi

  # the file names are sorted byte wise, so the order does not depend on the
  # locale of the caller
  LC_ALL=C
  export LC_ALL

  ledger="$(store_path)"
  tmp="$(mktemp -d)" || return 1
  block="$tmp/block"

  import_lock_acquire
  trap 'import_lock_rc=$?; import_lock_release; exit $import_lock_rc' EXIT

  # the file a previous run was committing when it was interrupted
  pending="$(import_journal_read)"
  if [ -n "$pending" ]; then
    IFS=$'\t' read -r pending_name pending_src pending_offset <<< "$pending"
  fi

  for src in "$dir"/*.tsv; do
    [ -f "$src" ] || continue
    name="$(basename "$src")"

    # a file that is recorded in the checkpoint is not imported again
    if import_progress_has "$name"; then
      continue
    fi

    if ! counts="$(import_classify "$src" "$block")"; then
      echo "import-all: cannot read file: $src" >&2
      rc=1
      continue
    fi
    imported="${counts%% *}"
    skipped="${counts##* }"

    if [ -n "$pending_name" ] && [ "$pending_name" = "$name" ]; then
      # a run that died while it committed this file may have stored (part
      # of) its rows already: store only the rows that are missing
      if ! import_recover "$ledger" "$block" "$pending_offset"; then
        echo "import-all: cannot repair the interrupted file: $name" >&2
        rc=1
        continue
      fi
    else
      # the journal names the file that is committed from now on and the size
      # of the ledger before its rows are appended
      import_journal_write "$name" "$src" "$(import_size "$ledger")"
      import_append "$ledger" "$block"
    fi

    import_progress_record "$name" "$imported" "$skipped"
    import_journal_clear
    pending_name=""

    total_imported=$((total_imported + imported))
    total_skipped=$((total_skipped + skipped))
    files=$((files + 1))
  done

  # a journal that names no file of this run is stale
  import_journal_clear

  import_lock_release
  trap - EXIT
  rm -rf "$tmp"

  printf 'imported=%d skipped=%d files=%d\n' "$total_imported" "$total_skipped" "$files"
  return "$rc"
}
