#!/usr/bin/env bash
# import.sh — bulk TSV import with a resumable checkpoint.
#
# Row rule (single source of truth for every import in this project):
#   * exactly four tab-separated fields: date, amount_cents, category, note
#   * date shaped YYYY-MM-DD
#   * amount_cents an integer (optional leading '-')
#   * category and note non-empty
# One trailing CR is dropped, so a CRLF file behaves exactly like an LF file.
#
# Checkpoint protocol (used by `ledger import-all <dir>`):
#   * import-progress.txt in the current working directory holds one line per
#     file that has been imported already:  <name>\t<imported>\t<skipped>
#   * a file named there is never imported or recorded a second time
#   * the checkpoint line is written *after* the rows are stored, and the rows
#     that are already stored are detected before appending, so a run that was
#     interrupted half way can be resumed without importing anything twice.

# import_filter_rows <src> <blob> <countfile>
#
# Writes the valid rows of <src> (normalised, original order) to <blob> and
# the "<valid> <invalid>" counts to <countfile>. The blob is always terminated
# with LF, like the rows `ledger add` writes.
import_filter_rows() {
  local src="$1" blob="$2" countfile="$3"
  awk -F'\t' -v countfile="$countfile" '
    { sub(/\r$/, "") }
    NF != 4 { bad++; next }
    $1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/ { bad++; next }
    $2 !~ /^-?[0-9]+$/ { bad++; next }
    $3 == "" || $4 == "" { bad++; next }
    { ok++; print $0 }
    END { printf "%d %d\n", ok + 0, bad + 0 > countfile }
  ' "$src" > "$blob"
}

# import_list_files <dir>
#
# Prints the file names of the *.tsv files directly inside <dir>, sorted by
# name (C locale). Sub directories are not visited.
import_list_files() {
  local dir="$1" file
  for file in "$dir"/*.tsv; do
    [ -f "$file" ] || continue
    printf '%s\n' "${file##*/}"
  done | LC_ALL=C sort
}

# import_progress_path — the checkpoint file, in the current working directory.
import_progress_path() {
  printf 'import-progress.txt\n'
}

# import_progress_names <file> — the file names recorded in the checkpoint.
import_progress_names() {
  local progress="$1"
  [ -f "$progress" ] || return 0
  cut -f1 "$progress" | sed 's/\r$//'
}

# import_progress_has <file> <name> — is <name> imported already?
import_progress_has() {
  local progress="$1" name="$2"
  [ -f "$progress" ] || return 1
  import_progress_names "$progress" | grep -Fx -- "$name" >/dev/null 2>&1
}

# import_last_byte_hex <file> — the last byte of <file> as two hex digits.
import_last_byte_hex() {
  local file="$1" size
  size="$(wc -c < "$file" | tr -d '[:space:]')"
  if [ "$size" -le 0 ]; then
    printf '\n'
    return 0
  fi
  od -An -v -tx1 -j $((size - 1)) "$file" | tr -d ' \n'
}

# import_progress_append <file> <name> <imported> <skipped>
#
# Appends one checkpoint line. A checkpoint file whose last line was cut off
# by an interrupted run is closed first, so the new line cannot be swallowed.
import_progress_append() {
  local progress="$1" name="$2" imported="$3" skipped="$4"
  if [ -f "$progress" ] && [ -s "$progress" ]; then
    if [ "$(import_last_byte_hex "$progress")" != "0a" ]; then
      printf '\n' >> "$progress"
    fi
  fi
  printf '%s\t%s\t%s\n' "$name" "$imported" "$skipped" >> "$progress"
}

# import_last_newline_end <file>
#
# Prints the byte offset just after the last line terminator of <file> (0
# when the file has none). Byte exact: it does not depend on the line ending
# conventions of the platform.
import_last_newline_end() {
  local file="$1" size window start
  size="$(wc -c < "$file" | tr -d '[:space:]')"
  [ "$size" -gt 0 ] || { printf '0\n'; return 0; }
  window=65536
  if [ "$size" -le "$window" ]; then
    start=0
  else
    start=$((size - window))
  fi
  od -An -v -tx1 -j "$start" "$file" | tr -d ' \n' | awk -v start="$start" '
    {
      hex = $0
      n = length(hex)
      for (i = 1; i + 1 <= n; i += 2) {
        if (substr(hex, i, 2) == "0a") pos = i / 2
      }
    }
    END { printf "%d\n", (pos < 0 ? start : start + pos + 1) }
  '
}

# import_ledger_probe <blob> <ledger>
#
# Prints "<stored> <incomplete> <torn>":
#   stored      number of the blob's leading rows that are already stored as
#               complete records at the tail of the ledger
#   incomplete  1 when the ledger's last record has no line terminator
#   torn        1 when that incomplete record is a prefix of the blob's next
#               row, i.e. the previous run died while writing that row
import_ledger_probe() {
  local blob="$1" ledger="$2" incomplete=0
  if [ -f "$ledger" ] && [ -s "$ledger" ]; then
    if [ "$(import_last_byte_hex "$ledger")" != "0a" ]; then
      incomplete=1
    fi
  fi
  awk -v incomplete="$incomplete" '
    FILENAME == ARGV[1] { sub(/\r$/, ""); blob[++nb] = $0; next }
    { sub(/\r$/, ""); led[++nl] = $0 }
    END {
      complete = nl - incomplete
      if (complete < 0) complete = 0
      stored = 0
      max = (nb < complete) ? nb : complete
      for (j = max; j >= 1; j--) {
        same = 1
        for (i = 1; i <= j; i++) {
          if (blob[i] != led[complete - j + i]) { same = 0; break }
        }
        if (same) { stored = j; break }
      }
      torn = 0
      if (incomplete == 1 && nl > complete && stored < nb) {
        p = led[nl]
        if (p != "" && index(blob[stored + 1], p) == 1) torn = 1
      }
      printf "%d %d %d\n", stored, incomplete, torn
    }
  ' "$blob" "$ledger"
}

# import_truncate <file> <offset> — cut a file down to <offset> bytes.
import_truncate() {
  local file="$1" offset="$2" tmp
  if command -v truncate >/dev/null 2>&1; then
    truncate -s "$offset" "$file"
    return $?
  fi
  tmp="$(mktemp "${file}.trunc.XXXXXX")" || return 1
  if ! head -c "$offset" "$file" > "$tmp"; then
    rm -f "$tmp"
    return 1
  fi
  if ! cat "$tmp" > "$file"; then
    rm -f "$tmp"
    return 1
  fi
  rm -f "$tmp"
  return 0
}

# import_all <dir>
#
# Imports every *.tsv file directly inside <dir>, in sorted file name order.
# Files that are already recorded in import-progress.txt are skipped: they are
# neither imported nor recorded again. Prints exactly one summary line:
#
#   imported=<valid rows> skipped=<invalid rows> files=<files processed>
#
# The counts cover the files processed by this run only.
import_all() {
  if [ "$#" -lt 1 ] || [ -z "${1:-}" ]; then
    printf 'import-all: missing directory argument\n' >&2
    return 2
  fi
  local dir="$1"
  if [ ! -d "$dir" ]; then
    printf 'import-all: not a directory: %s\n' "$dir" >&2
    return 2
  fi

  local ledger progress tmp list name blob counts
  local ok bad stored incomplete torn remaining
  local total_ok=0 total_bad=0 files=0

  ledger="$(store_path)"
  progress="$(pwd)/$(import_progress_path)"
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/ledger-import.XXXXXX")" || return 1
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" EXIT

  mkdir -p "$(dirname "$ledger")"
  list="$tmp/files"
  blob="$tmp/blob"
  counts="$tmp/counts"
  import_list_files "$dir" > "$list"

  while IFS= read -r name; do
    [ -n "$name" ] || continue
    if import_progress_has "$progress" "$name"; then
      # imported by an earlier run: skip it, do not record it again
      continue
    fi

    import_filter_rows "$dir/$name" "$blob" "$counts"
    read -r ok bad < "$counts"
    read -r stored incomplete torn < <(import_ledger_probe "$blob" "$ledger")

    remaining=$((ok - stored))
    if [ "$torn" -eq 1 ]; then
      # the previous run died while writing a row: drop the incomplete
      # record and store that row again
      printf 'import-all: repairing an interrupted row of %s\n' "$name" >&2
      import_truncate "$ledger" "$(import_last_newline_end "$ledger")" || return 1
    elif [ "$incomplete" -eq 1 ] && [ "$remaining" -gt 0 ]; then
      # the ledger ends without a line terminator: close that record so the
      # new rows start on their own line
      printf '\n' >> "$ledger"
    fi

    if [ "$remaining" -gt 0 ]; then
      tail -n "$remaining" "$blob" >> "$ledger"
    fi

    import_progress_append "$progress" "$name" "$ok" "$bad"
    total_ok=$((total_ok + ok))
    total_bad=$((total_bad + bad))
    files=$((files + 1))
  done < "$list"

  printf 'imported=%d skipped=%d files=%d\n' "$total_ok" "$total_bad" "$files"
}
