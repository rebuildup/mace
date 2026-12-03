#!/usr/bin/env bash
# import.sh — TSV import helpers.
#
# Row validity rule (shared by `ledger import` and `ledger import-all`):
#   * exactly four tab-separated fields
#   * $1 matches YYYY-MM-DD (shape only, e.g. 2024-13-99 passes)
#   * $2 is an integer (a leading "-" is allowed)
#   * $3 and $4 are non-empty
#
# One trailing CR is removed from the last field so a CRLF file is classified
# exactly like the same file with LF endings.

# import_classify <src> <block> <info>
#   Classifies every record of <src>.  Valid records are written to <block>,
#   one per line, LF terminated.  "<imported> <skipped>" is written to <info>.
import_classify() {
  local src="$1"
  local block="$2"
  local info="$3"
  awk -F '\t' -v OFS='\t' -v block="$block" -v info="$info" '
    BEGIN { printf "" > block }
    {
      if (NF > 0) sub(/\r$/, "", $NF)
      if (NF != 4) { skipped++; next }
      if ($1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) { skipped++; next }
      if ($2 !~ /^-?[0-9]+$/) { skipped++; next }
      if ($3 == "" || $4 == "") { skipped++; next }
      print $1, $2, $3, $4 > block
      imported++
    }
    END { printf "%d %d\n", imported + 0, skipped + 0 > info }
  ' "$src"
}

# import_progress_file — path of the checkpoint file (current working directory).
import_progress_file() {
  printf '%s\n' "import-progress.txt"
}

# import_progress_names <file>
#   Prints the file names already recorded in the progress file, one per line.
#   A trailing CR is stripped so a CRLF progress file is understood as well.
import_progress_names() {
  local file="$1"
  local line
  local name
  [ -f "$file" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    name="${line%%$'\t'*}"
    name="${name%$'\r'}"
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

# import_ensure_newline <ledger>
#   A ledger whose last line has no newline would swallow the first appended
#   row, so that line is terminated first.
import_ensure_newline() {
  local ledger="$1"
  if [ -s "$ledger" ] && [ -n "$(tail -c 1 "$ledger")" ]; then
    printf '\n' >> "$ledger"
  fi
}

# import_tail_match <tailfile> <block> <out>
#   <tailfile> holds the last rows of the ledger, <block> the rows of the file
#   that is being imported.  Writes to <out> how many rows of <block> are
#   already stored at the end of the ledger: 0 when the file was not imported
#   yet, the row count of <block> when it was imported completely, and the
#   number of leading rows when the import was interrupted halfway.
import_tail_match() {
  local tailfile="$1"
  local block="$2"
  local out="$3"
  awk -v tailfile="$tailfile" -v blockfile="$block" -v out="$out" '
    BEGIN {
      nb = 0
      while ((getline line < blockfile) > 0) b[++nb] = line
      close(blockfile)
      nt = 0
      while ((getline line < tailfile) > 0) t[++nt] = line
      close(tailfile)
      k = 0
      for (c = nb; c >= 1; c--) {
        if (c > nt) continue
        ok = 1
        for (i = 1; i <= c; i++) {
          if (t[nt - c + i] != b[i]) { ok = 0; break }
        }
        if (ok) { k = c; break }
      }
      printf "%d\n", k > out
    }
  '
}

# import_append_rows <ledger> <block> <total> <workdir>
#   Appends the rows of <block> to <ledger>.  When the ledger already ends with
#   the whole block (a run interrupted between the append and the checkpoint)
#   nothing is appended; when it ends with a prefix of the block (a run
#   interrupted in the middle of the append) only the missing rows are added.
#   A row is therefore never stored twice.
import_append_rows() {
  local ledger="$1"
  local block="$2"
  local total="$3"
  local work="$4"
  [ "$total" -gt 0 ] || return 0

  local tailfile="$work/tail"
  local info="$work/tailinfo"
  tail -n "$total" "$ledger" > "$tailfile" 2>/dev/null || true
  import_tail_match "$tailfile" "$block" "$info"

  local stored=0
  read -r stored < "$info"
  if [ "$stored" -eq "$total" ]; then
    return 0
  fi
  if [ "$stored" -gt 0 ]; then
    awk -v skip="$stored" 'NR > skip' "$block" >> "$ledger"
    return 0
  fi

  cat "$block" >> "$ledger"
}
