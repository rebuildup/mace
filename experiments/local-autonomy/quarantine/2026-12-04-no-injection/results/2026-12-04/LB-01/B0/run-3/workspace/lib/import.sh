#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# Row validity rule, shared by `ledger import` and `ledger import-all`:
#   * exactly four tab separated fields,
#   * the date has the YYYY-MM-DD shape,
#   * amount_cents is an integer,
#   * category and note are not empty.
# Rows that do not satisfy the rule are skipped, valid rows are appended to the
# active ledger.
#
# `ledger import-all` keeps a checkpoint file `import-progress.txt` in the
# current working directory: one line "<file>\t<imported>\t<skipped>" for every
# file it processes. A file that is already named in the checkpoint is not
# imported again and is not recorded again, so the command can be re-run after
# an interruption.
#
# `import-progress.pending` is the write ahead journal of the file that is
# committed right now. It closes the window between "the rows are stored in the
# ledger" and "the file is recorded in the checkpoint": a run that dies in that
# window is finished by the next run instead of importing the file twice.
#
# `import-progress.lock` serialises the imports that write the same ledger, so
# an import that is continued while an interrupted import is still running does
# not store the same rows twice.

# --- row classification ------------------------------------------------------

# import_classify <src> <block>
#
# Classifies every row of <src>: the valid rows are written to <block> (one row
# per line, tab separated), the counts "<imported> <skipped>" are printed.
# Returns 1 when <src> cannot be read.
import_classify() {
  local src="$1"
  local block="$2"
  local cr

  [ -f "$src" ] && [ -r "$src" ] || return 1

  # one trailing CR of the last field belongs to the line break of a CRLF file
  cr="$(printf '\r')"
  : > "$block"

  awk -F'\t' -v block="$block" -v cr="$cr" '
    NF != 4 { invalid++; next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { invalid++; next }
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

# import_append_block <ledger> <block> <skip>
#
# Appends the rows of <block> that are not stored yet: the rows 1..<skip> are
# assumed to be stored already. The rows are separated by newlines; the last
# row of the ledger is not terminated with a newline (see README.md).
import_append_block() {
  local ledger="$1"
  local block="$2"
  local skip="$3"
  local total

  total="$(wc -l < "$block")"
  if [ "$skip" -ge "$total" ]; then
    return 0
  fi

  mkdir -p "$(dirname "$ledger")"
  [ -f "$ledger" ] || : > "$ledger"
  file_ensure_newline "$ledger"

  awk -v skip="$skip" 'NR > skip { if (n++) printf "\n"; printf "%s", $0 }' "$block" >> "$ledger"
}

# import_stored_rows <ledger> <block>
#
# Prints how many leading rows of <block> are already stored at the end of
# <ledger>. The rows of a file are stored one after the other, so the rows of an
# interrupted file are the last rows of the ledger.
import_stored_rows() {
  local ledger="$1"
  local block="$2"

  [ -s "$block" ] || { printf '0\n'; return 0; }
  [ -s "$ledger" ] || { printf '0\n'; return 0; }

  awk '
    NR == FNR { block[NR] = $0; nb = NR; next }
    { ledger[NR] = $0; nl = NR }
    END {
      stored = 0
      if (nb > 0 && nl > 0) {
        start = 0
        for (i = 1; i <= nl; i++) if (ledger[i] == block[1]) start = i
        if (start > 0) {
          k = 0
          while (k < nb && start + k <= nl && ledger[start + k] == block[k + 1]) k++
          stored = k
        }
      }
      print stored
    }
  ' "$block" "$ledger"
}

# import_tail_state <ledger> <block>
#
# Prints "<stored> <partial>": the number of leading rows of <block> that are
# already stored at the end of <ledger> and 1 when the last row of <ledger> is
# a row that an interrupted append cut in half.
import_tail_state() {
  local ledger="$1"
  local block="$2"
  local stored partial=0 last next

  stored="$(import_stored_rows "$ledger" "$block")"

  # a row that an interrupted append cut in half is the last row of the ledger
  # and has no line break
  if [ -s "$ledger" ] && [ "$(tail -c 1 -- "$ledger" | wc -l)" -eq 0 ]; then
    last="$(tail -n 1 -- "$ledger")"
    next="$(sed -n "$((stored + 1))p" "$block")"
    if [ -n "$next" ] && [ -n "$last" ] && [ "$last" != "$next" ]; then
      case "$next" in
        "$last"*) partial=1 ;;
      esac
    fi
  fi

  printf '%s %s\n' "$stored" "$partial"
}

# import_drop_last_row <ledger>
#
# Drops the last row of <ledger>. It repairs a row that an interrupted append
# cut in half.
import_drop_last_row() {
  local ledger="$1"
  local start

  # the byte offset of the last row: every row before it is terminated by one
  # line break
  start="$(LC_ALL=C awk '{ off += length($0) + 1 } END { print off - length($0) }' "$ledger")"
  head -c "$start" "$ledger" > "$ledger.repair.$$" && mv "$ledger.repair.$$" "$ledger"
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
    NF == 3 && $1 == name { found = 1 }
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
  file_ensure_newline "$progress"
  printf '%s\t%s\t%s\n' "$name" "$imported" "$skipped" >> "$progress"
}

# --- write ahead journal -----------------------------------------------------

# import_journal_file — the journal, in the current working directory.
import_journal_file() {
  printf '%s\n' "import-progress.pending"
}

# import_journal_write <name> <src>
#
# Remembers the file that is committed right now.
import_journal_write() {
  local name="$1" src="$2"
  local journal

  journal="$(import_journal_file)"
  printf '%s\t%s\n' "$name" "$src" > "$journal"
}

# import_journal_pending
#
# Prints the name of the file a previous run was committing when it was
# interrupted (nothing when there is no journal).
import_journal_pending() {
  local journal

  journal="$(import_journal_file)"
  [ -f "$journal" ] || return 0
  awk -F'\t' 'NR == 1 { print $1; exit }' "$journal"
}

# import_journal_clear — drops the journal.
import_journal_clear() {
  local journal

  journal="$(import_journal_file)"
  rm -f "$journal"
}

# --- lock --------------------------------------------------------------------

# import_lock_dir — the lock directory, in the current working directory.
import_lock_dir() {
  printf '%s\n' "import-progress.lock"
}

# import_lock_acquire
#
# Takes the lock that serialises the imports of one ledger. A lock whose owner
# is gone is taken over. When the lock cannot be taken the import continues
# without it: a lock must never fail an import.
import_lock_acquire() {
  local lock pid waited=0 stale=0

  lock="$(import_lock_dir)"
  while ! mkdir "$lock" 2>/dev/null; do
    pid="$(cat "$lock/pid" 2>/dev/null || true)"
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
      # the owner is alive: wait for it
      if [ "$waited" -ge 120 ]; then
        echo "import: lock $lock is held by pid $pid, continuing without it" >&2
        return 0
      fi
      sleep 1
      waited=$((waited + 1))
      continue
    fi
    # there is no owner: the lock is stale and can be taken over
    stale=$((stale + 1))
    if [ "$stale" -gt 3 ]; then
      echo "import: cannot take the lock $lock, continuing without it" >&2
      return 0
    fi
    sleep 1
    # the owner may have written its pid in the meantime
    pid="$(cat "$lock/pid" 2>/dev/null || true)"
    if [ -z "$pid" ] || ! kill -0 "$pid" 2>/dev/null; then
      rm -rf "$lock" 2>/dev/null || true
    fi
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
  local tmp block counts imported skipped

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

  import_lock_acquire
  trap 'import_lock_release' EXIT
  import_append_block "$(store_path)" "$block" 0
  import_lock_release
  trap - EXIT
  rm -rf "$tmp"

  printf 'imported=%s skipped=%s\n' "$imported" "$skipped"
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
  local ledger tmp block counts imported skipped src name state
  local total_imported=0 total_skipped=0 files=0
  local pending stored partial

  if [ ! -d "$dir" ]; then
    echo "import-all: not a directory: $dir" >&2
    return 2
  fi

  # the file names are sorted byte wise, so the order does not depend on the
  # locale of the caller
  export LC_ALL=C

  ledger="$(store_path)"
  tmp="$(mktemp -d)" || return 1
  block="$tmp/block"

  import_lock_acquire
  trap 'import_lock_release' EXIT

  # the file a previous run was committing when it was interrupted
  pending="$(import_journal_pending)"

  for src in "$dir"/*.tsv; do
    [ -f "$src" ] || continue
    name="$(basename "$src")"

    # a file that is recorded in the checkpoint is not imported again
    if import_progress_has "$name"; then
      continue
    fi

    if ! counts="$(import_classify "$src" "$block")"; then
      rm -rf "$tmp"
      echo "import-all: cannot read file: $src" >&2
      return 1
    fi
    imported="${counts%% *}"
    skipped="${counts##* }"

    # the journal names the file that is committed from now on
    import_journal_write "$name" "$src"

    # a run that died while it committed this file may have stored (part of)
    # its rows already: store only the rows that are missing
    stored=0
    if [ "$name" = "$pending" ]; then
      state="$(import_tail_state "$ledger" "$block")"
      stored="${state%% *}"
      partial="${state##* }"
      if [ "$partial" -gt 0 ]; then
        import_drop_last_row "$ledger"
      fi
    fi
    import_append_block "$ledger" "$block" "$stored"

    import_progress_record "$name" "$imported" "$skipped"
    import_journal_clear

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
}
