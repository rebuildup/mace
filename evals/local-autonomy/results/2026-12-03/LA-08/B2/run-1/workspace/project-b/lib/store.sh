#!/usr/bin/env bash
# store.sh — ledger file access helpers.

store_path() {
  if [ -n "${LEDGER_FILE:-}" ]; then
    printf '%s\n' "$LEDGER_FILE"
  else
    printf '%s\n' "${LEDGER_PROJECT_ROOT:?}/data/ledger.tsv"
  fi
}

store_append() {
  local amount="$1"
  local category="$2"
  local note="$3"
  local file
  file="$(store_path)"
  mkdir -p "$(dirname "$file")"
  printf '%s\t%s\t%s\t%s\n' "$(date +%F)" "$amount" "$category" "$note" >> "$file"
}

store_read() {
  local file
  file="$(store_path)"
  if [ -f "$file" ]; then
    cat "$file"
  fi
}

# store_abs_path <file>
# Prints the absolute path of <file> when its directory exists, otherwise the
# path is printed unchanged.
store_abs_path() {
  local file="$1"
  local dir
  local base
  dir="$(dirname "$file")"
  base="$(basename "$file")"
  if [ -d "$dir" ]; then
    printf '%s/%s\n' "$(cd "$dir" && pwd)" "$base"
  else
    printf '%s\n' "$file"
  fi
}

# store_is_same_file <a> <b>
# True when <a> and <b> designate the same file. The comparison resolves
# symlinks and ".." components and honours the case sensitivity of the
# filesystem, so every spelling of a ledger path is recognised.
store_is_same_file() {
  local a="$1"
  local b="$2"
  [ -e "$a" ] || return 1
  [ -e "$b" ] || return 1
  [ "$a" -ef "$b" ]
}

# store_export <dest>
# Writes the rows of the active ledger file to <dest>, keeping the TSV layout
# of the ledger (date, amount_cents, category, note), so the result can be
# handed to another project and read back with the same format.
# Missing parent directories of <dest> are created, exporting onto the active
# ledger file itself is refused and an unreadable active ledger yields an
# empty file.
store_export() {
  local dest="$1"
  local file
  local dest_dir
  file="$(store_path)"

  # Refuse to export onto the active ledger file: the comparison resolves
  # symlinks and ".." components, so no spelling of the ledger path can
  # truncate it.
  if store_is_same_file "$dest" "$file"; then
    echo "export destination is the active ledger file: $dest" >&2
    return 2
  fi

  dest_dir="$(dirname "$dest")"
  mkdir -p "$dest_dir"

  # Check again now that the destination directory exists: a path such as
  # "new/../data/ledger.tsv" only resolves to the ledger once "new" is there.
  if store_is_same_file "$dest" "$file"; then
    echo "export destination is the active ledger file: $dest" >&2
    return 2
  fi

  if [ -f "$file" ] && [ -r "$file" ]; then
    cat "$file" > "$dest"
  else
    : > "$dest"
  fi
}

# store_lock_is_stale <lock_dir>
# True when a lock directory was left behind by an import that is gone: its
# owner process no longer exists and the lock has been held for more than a
# minute. A lock that is still being set up or is still young is never stale.
store_lock_is_stale() {
  local lock_dir="$1"
  local pid
  local created
  local now
  pid="$(cat "$lock_dir/pid" 2>/dev/null || true)"
  created="$(cat "$lock_dir/created" 2>/dev/null || true)"
  case "$pid" in
    '' | *[!0-9]*) return 1 ;;
  esac
  case "$created" in
    '' | *[!0-9]*) return 1 ;;
  esac
  now="$(date +%s)"
  [ "$((now - created))" -ge 60 ] || return 1
  if kill -0 "$pid" 2>/dev/null; then
    return 1
  fi
  return 0
}

# store_import <src>
# Appends the valid rows of the TSV file <src> to the active ledger file and
# prints the summary line
#
#   imported=<valid_row_count> skipped=<invalid_row_count>
#
# A row is valid when it has exactly four tab separated fields, the date
# matches YYYY-MM-DD, the amount is an integer and both the category and the
# note are non-empty. Invalid rows are skipped and reported on stderr.
#
# Receiving a file is idempotent: the ledger keeps as many copies of a row as
# the handover file holds, so the same handover can be replayed without
# duplicating entries while repeated transactions in one file are all kept.
# The summary counts the rows of <src>, not only the rows that were appended.
#
# Imports of one ledger are serialised with a lock directory, so two
# concurrent deliveries cannot append the same rows twice. A lock left behind
# by a killed import is reclaimed once its owner is gone.
store_import() {
  local src="$1"
  local file
  local lock_dir
  local waited=0

  file="$(store_path)"

  if [ ! -f "$src" ] || [ ! -r "$src" ]; then
    echo "cannot read import file: $src" >&2
    return 2
  fi

  mkdir -p "$(dirname "$file")"
  lock_dir="$(dirname "$file")/.$(basename "$file").import.lock"
  while ! mkdir "$lock_dir" 2>/dev/null; do
    if store_lock_is_stale "$lock_dir"; then
      echo "reclaiming the stale import lock $lock_dir" >&2
      rm -rf "$lock_dir"
      continue
    fi
    waited=$((waited + 1))
    if [ "$waited" -ge 30 ]; then
      echo "cannot lock $file for import: another import may be running" >&2
      return 2
    fi
    sleep 1
  done
  printf '%s\n' "$$" > "$lock_dir/pid"
  printf '%s\n' "$(date +%s)" > "$lock_dir/created"

  (
    local work=""
    local rows
    local report
    local counts
    local valid
    local invalid

    trap 'rm -rf "$work" "$lock_dir"' EXIT

    work="$(mktemp -d)"
    rows="$work/rows.tsv"
    report="$work/report.log"
    : > "$rows"
    : > "$report"

    counts="$(awk -v ledger="$file" -v rows="$rows" -v report="$report" '
      BEGIN {
        FS = "\t"
        while ((getline existing < ledger) > 0) {
          sub(/\r$/, "", existing)
          held[existing]++
        }
        close(ledger)
      }
      {
        row = $0
        sub(/\r$/, "", row)
        if (split(row, field, "\t") != 4) {
          invalid++
          printf("skipping line %d: expected 4 tab separated fields\n", NR) >> report
          next
        }
        if (field[1] !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) {
          invalid++
          printf("skipping line %d: invalid date\n", NR) >> report
          next
        }
        if (field[2] !~ /^-?[0-9]+$/) {
          invalid++
          printf("skipping line %d: invalid amount\n", NR) >> report
          next
        }
        if (field[3] == "") {
          invalid++
          printf("skipping line %d: empty category\n", NR) >> report
          next
        }
        if (field[4] == "") {
          invalid++
          printf("skipping line %d: empty note\n", NR) >> report
          next
        }
        valid++
        taken[row]++
        if (taken[row] > held[row]) {
          print row >> rows
        }
      }
      END {
        printf("%d %d\n", valid, invalid)
      }
    ' "$src")"

    valid="${counts%% *}"
    invalid="${counts##* }"

    if [ -s "$rows" ]; then
      cat "$rows" >> "$file"
    fi
    cat "$report" >&2

    printf 'imported=%s skipped=%s\n' "$valid" "$invalid"
  )
}
