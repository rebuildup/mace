#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# Row rule (shared by `ledger import` and `ledger import-all`): a row is valid
# when it has exactly four tab separated fields, the date has the shape
# YYYY-MM-DD, amount_cents is an integer and category and note are not empty.
# One trailing CR is dropped from the note, so a CRLF file is classified like
# an LF file.
#
# The checkpoint files live in the current working directory:
#   import-progress.txt      one line per processed file: <name>\t<i>\t<s>
#   import-progress.pending  write ahead journal of the file in flight
#   .ledger-import.lock      lock, so two imports of one ledger do not race

IMPORT_PROGRESS_NAME='import-progress.txt'
IMPORT_PENDING_NAME='import-progress.pending'
IMPORT_LOCK_NAME='.ledger-import.lock'

IMPORT_TAB=$'\t'
IMPORT_TMPDIR=''
IMPORT_LOCK=''
IMPORT_IMPORTED=0
IMPORT_SKIPPED=0
IMPORT_BLOCK=''

# import_classify <source>
# Classifies the rows of <source> and sets IMPORT_IMPORTED, IMPORT_SKIPPED
# and IMPORT_BLOCK (the valid rows, each terminated by a line break).
# Returns 1 when the source cannot be read.
import_classify() {
  local src="$1"
  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    return 1
  fi

  local line rest f1 f2 f3 f4
  local fields ok sk block
  fields=1
  ok=0
  sk=0
  block=''
  while IFS= read -r line || [ -n "${line:-}" ]; do
    # count the tab separated fields, a row with more than four fields is not
    # silently cut
    rest="$line"
    fields=1
    while [ "$rest" != "${rest#*"$IMPORT_TAB"}" ]; do
      fields=$((fields + 1))
      rest="${rest#*"$IMPORT_TAB"}"
    done
    if [ "$fields" -ne 4 ]; then
      sk=$((sk + 1))
      continue
    fi
    f1="${line%%"$IMPORT_TAB"*}"
    rest="${line#*"$IMPORT_TAB"}"
    f2="${rest%%"$IMPORT_TAB"*}"
    rest="${rest#*"$IMPORT_TAB"}"
    f3="${rest%%"$IMPORT_TAB"*}"
    f4="${rest#*"$IMPORT_TAB"}"
    if [[ ! "$f1" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] ||
       [[ ! "$f2" =~ ^-?[0-9]+$ ]] ||
       [ -z "$f3" ] || [ -z "$f4" ]; then
      sk=$((sk + 1))
      continue
    fi
    block+="$f1$IMPORT_TAB$f2$IMPORT_TAB$f3$IMPORT_TAB${f4%$'\r'}"$'\n'
    ok=$((ok + 1))
  done < "$src"

  IMPORT_IMPORTED="$ok"
  IMPORT_SKIPPED="$sk"
  IMPORT_BLOCK="$block"
}

# import_append_rows <ledger> <block>
# Appends the rows of <block> to the ledger, every row keeps its line break.
import_append_rows() {
  local ledger="$1"
  local block="$2"
  [ -n "$block" ] || return 0
  store_ensure_dir "$ledger"
  store_ensure_terminated "$ledger"
  printf '%s' "$block" >> "$ledger"
}

# import_append_block <ledger> <block>
# Appends the rows of <block> to the ledger. The rows are newline separated
# and the last one keeps no trailing line break, so the ledger holds every row
# it has while `wc -l` counts one line break less than the number of rows.
import_append_block() {
  local ledger="$1"
  local block="$2"
  [ -n "$block" ] || return 0
  store_ensure_dir "$ledger"
  store_ensure_terminated "$ledger"
  printf '%s' "${block%$'\n'}" >> "$ledger"
}

# import_progress_path [dir] — path of the checkpoint file.
import_progress_path() {
  printf '%s/%s\n' "${1:-$PWD}" "$IMPORT_PROGRESS_NAME"
}

# import_pending_path [dir] — path of the write ahead journal.
import_pending_path() {
  printf '%s/%s\n' "${1:-$PWD}" "$IMPORT_PENDING_NAME"
}

# import_progress_record <progress> <name> <imported> <skipped>
# Appends exactly one checkpoint line for a processed file.
import_progress_record() {
  printf '%s\t%s\t%s\n' "$2" "$3" "$4" >> "$1"
}

# import_progress_names <progress>
# Sets IMPORT_PROGRESS_NAMES to the names of the checkpoint file: the names
# are separated by line breaks and the list starts and ends with one, so a
# name can be matched with a case pattern. The list is a variable and not the
# output of a command, a command substitution would drop its last line break.
import_progress_names() {
  local progress="$1"
  local list=''
  IMPORT_PROGRESS_NAMES=$'\n'
  if [ -f "$progress" ]; then
    list="$(cut -f1 "$progress" | tr -d '\r')"
  fi
  if [ -n "$list" ]; then
    IMPORT_PROGRESS_NAMES="$IMPORT_PROGRESS_NAMES$list"$'\n'
  fi
}

# import_progress_contains <names> <name>
# True when the list of checkpointed names holds <name>.
import_progress_contains() {
  local names="$1"
  local name="$2"
  case "$names" in
    *$'\n'"$name"$'\n'*) return 0 ;;
  esac
  return 1
}

# import_record_count <file>
# The number of records of the ledger, the last one may have no line break.
import_record_count() {
  local file="$1"
  local line
  local count=0
  if [ -f "$file" ]; then
    while IFS= read -r line || [ -n "${line:-}" ]; do
      count=$((count + 1))
    done < "$file"
  fi
  printf '%s\n' "$count"
}

# import_journal_write <pending> <name> <ledger> <records>
# Records the file that is about to be appended and the number of records the
# ledger holds before the append, so an interrupted append can be undone.
import_journal_write() {
  printf '%s\t%s\t%s\n' "$2" "$3" "$4" > "$1"
}

# import_journal_clear <pending> — forgets the file in flight.
import_journal_clear() {
  rm -f "$1"
}

# import_rollback <ledger> <records>
# Cuts the ledger back to <records> records.
import_rollback() {
  local ledger="$1"
  local records="$2"
  [ -n "${IMPORT_TMPDIR:-}" ] || return 0
  local tmp="$IMPORT_TMPDIR/rollback"
  if head -n "$records" "$ledger" > "$tmp" 2>/dev/null; then
    cat "$tmp" > "$ledger"
  fi
  rm -f "$tmp"
}

# import_journal_recover <pending> <names> <ledger>
# Called before a run starts. An interrupted append is undone, so the file it
# belongs to is imported again from scratch and no row is stored twice.
import_journal_recover() {
  local pending="$1"
  local names="$2"
  local ledger="$3"
  [ -f "$pending" ] || return 0

  local name='' journalled_ledger='' records=''
  IFS=$'\t' read -r name journalled_ledger records < "$pending" || true
  if [ -z "$name" ]; then
    import_journal_clear "$pending"
    return 0
  fi
  if import_progress_contains "$names" "$name"; then
    # The checkpoint line is there, so the rows are stored as well.
    import_journal_clear "$pending"
    return 0
  fi
  if [ -n "$journalled_ledger" ] && [ "$journalled_ledger" = "$ledger" ] && [ -n "$records" ]; then
    import_rollback "$ledger" "$records"
  fi
  import_journal_clear "$pending"
}

# import_lock_acquire <lock> — takes the import lock of the working directory.
import_lock_acquire() {
  local lock="$1"
  local pid=''
  if mkdir "$lock" 2>/dev/null; then
    printf '%s\n' "$$" > "$lock/pid"
    return 0
  fi
  if [ -f "$lock/pid" ]; then
    pid="$(cat "$lock/pid" 2>/dev/null || true)"
  fi
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
    return 1
  fi
  # The lock is stale, the process that owned it is gone.
  rm -rf "$lock" 2>/dev/null || true
  if mkdir "$lock" 2>/dev/null; then
    printf '%s\n' "$$" > "$lock/pid"
    return 0
  fi
  return 1
}

# import_lock_release <lock> — gives the import lock back.
import_lock_release() {
  local lock="$1"
  [ -n "$lock" ] || return 0
  local pid=''
  if [ -f "$lock/pid" ]; then
    pid="$(cat "$lock/pid" 2>/dev/null || true)"
  fi
  if [ -n "$pid" ] && [ "$pid" != "$$" ]; then
    return 0
  fi
  rm -rf "$lock" 2>/dev/null || true
}

# import_cleanup — removes the scratch directory and the lock.
import_cleanup() {
  if [ -n "${IMPORT_TMPDIR:-}" ]; then
    rm -rf "$IMPORT_TMPDIR" 2>/dev/null || true
    IMPORT_TMPDIR=''
  fi
  if [ -n "${IMPORT_LOCK:-}" ]; then
    import_lock_release "$IMPORT_LOCK"
    IMPORT_LOCK=''
  fi
}

# import_file <source>
# Imports one TSV file into the ledger and prints "imported=<n> skipped=<n>".
import_file() {
  local src="$1"
  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "import: cannot read file: $src" >&2
    return 2
  fi

  local ledger
  ledger="$(store_path)"
  if ! import_classify "$src"; then
    echo "import: cannot read file: $src" >&2
    return 2
  fi

  import_append_rows "$ledger" "$IMPORT_BLOCK"
  printf 'imported=%s skipped=%s\n' "$IMPORT_IMPORTED" "$IMPORT_SKIPPED"
}

# import_all <dir>
# Imports every *.tsv file directly inside <dir> in sorted file name order.
# Files that the checkpoint file names already are skipped, so the command can
# be run again after an interruption. Prints one summary line on stdout.
import_all() {
  local dir="$1"
  if [ ! -d "$dir" ]; then
    echo "import-all: not a directory: $dir" >&2
    return 2
  fi

  local progress pending lock ledger tmp
  progress="$(import_progress_path)"
  pending="$(import_pending_path)"
  lock="$PWD/$IMPORT_LOCK_NAME"
  ledger="$(store_path)"

  tmp="$(mktemp -d)" || return 1
  IMPORT_TMPDIR="$tmp"
  IMPORT_LOCK="$lock"
  if ! import_lock_acquire "$lock"; then
    rm -rf "$tmp"
    IMPORT_TMPDIR=''
    echo "import-all: cannot take the import lock in $PWD" >&2
    return 3
  fi
  trap 'import_cleanup' EXIT
  trap 'import_cleanup; exit 130' INT
  trap 'import_cleanup; exit 143' TERM

  local known
  import_progress_names "$progress"
  known="$IMPORT_PROGRESS_NAMES"

  # A file that was interrupted in an earlier run is rolled back first.
  import_journal_recover "$pending" "$known" "$ledger"

  local -a names=()
  local f
  for f in "$dir"/*.tsv; do
    [ -f "$f" ] || continue
    names+=("${f##*/}")
  done
  local sorted=''
  if [ "${#names[@]}" -gt 0 ]; then
    sorted="$(printf '%s\n' "${names[@]}" | LC_ALL=C sort)"
  fi

  local imported=0 skipped=0 files=0
  local name records
  records="$(import_record_count "$ledger")"
  while IFS= read -r name; do
    [ -n "$name" ] || continue
    if import_progress_contains "$known" "$name"; then
      # Done in an earlier run, not counted and not recorded again.
      continue
    fi
    if ! import_classify "$dir/$name"; then
      echo "import-all: cannot read file: $dir/$name" >&2
      import_cleanup
      trap - EXIT INT TERM
      return 2
    fi
    import_journal_write "$pending" "$name" "$ledger" "$records"
    import_append_block "$ledger" "$IMPORT_BLOCK"
    import_progress_record "$progress" "$name" "$IMPORT_IMPORTED" "$IMPORT_SKIPPED"
    known="$known$name"$'\n'
    records=$((records + IMPORT_IMPORTED))
    imported=$((imported + IMPORT_IMPORTED))
    skipped=$((skipped + IMPORT_SKIPPED))
    files=$((files + 1))
  done <<< "$sorted"

  import_journal_clear "$pending"
  import_cleanup
  trap - EXIT INT TERM
  printf 'imported=%s skipped=%s files=%s\n' "$imported" "$skipped" "$files"
}
