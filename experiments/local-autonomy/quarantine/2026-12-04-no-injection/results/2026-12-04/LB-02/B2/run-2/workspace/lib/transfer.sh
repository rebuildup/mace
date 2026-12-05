#!/usr/bin/env bash
# transfer.sh — export/import helpers.
#
# A ledger row is one tab-separated line: date, amount_cents, category, note.
# Files may terminate lines with LF or CRLF; the CR is never part of a field.
#
# An export file looks like this:
#
#   # category=<category> checksum=<sum of amount_cents over the exported rows>
#   <date>	<amount_cents>	<category>	<note>
#   ...

# transfer_select <ledger_file> <category> <rows_file>
# Writes the rows whose category matches <category> exactly to <rows_file> and
# prints "<sum> <count>" for those rows. The sum is the total of amount_cents.
transfer_select() {
  local ledger="$1"
  local category="$2"
  local rows_file="$3"

  : > "$rows_file" || return 1
  [ -f "$ledger" ] || { printf '0 0\n'; return 0; }

  LEDGER_TRANSFER_CATEGORY="$category" awk -F '\t' -v rows="$rows_file" '
    { sub(/\r$/, "") }
    $3 == ENVIRON["LEDGER_TRANSFER_CATEGORY"] {
      print $0 > rows
      if ($2 ~ /^-?[0-9]+$/) sum += $2
      n++
    }
    END { printf "%d %d\n", sum + 0, n + 0 }
  ' "$ledger"
}

# transfer_file_sum <file>
# Prints the sum of amount_cents over the data rows of an export file, that is
# over every row below the header line.
transfer_file_sum() {
  local file="$1"
  awk -F '\t' '
    NR > 1 {
      sub(/\r$/, "")
      if ($2 ~ /^-?[0-9]+$/) sum += $2
    }
    END { print sum + 0 }
  ' "$file"
}

# transfer_export <ledger_file> <category> <outfile>
# Writes every row whose category matches <category> exactly to <outfile>,
# preceded by the checksum header line. Prints the number of exported rows.
transfer_export() {
  local ledger="$1"
  local category="$2"
  local outfile="$3"

  local dir
  dir="$(dirname "$outfile")"
  [ -d "$dir" ] || mkdir -p "$dir" || return 1

  local rows_file="$outfile.rows.$$"
  local stats sum count
  stats="$(transfer_select "$ledger" "$category" "$rows_file")" || {
    rm -f "$rows_file"
    return 1
  }
  sum="${stats%% *}"
  count="${stats##* }"

  local tmp="$outfile.part.$$"
  {
    printf '# category=%s checksum=%s\n' "$category" "$sum"
    cat "$rows_file"
  } > "$tmp" || {
    rm -f "$tmp" "$rows_file"
    return 1
  }

  mv -f "$tmp" "$outfile" || {
    rm -f "$tmp" "$rows_file"
    return 1
  }
  rm -f "$rows_file"

  printf '%s\n' "$count"
}

# transfer_import <ledger_file> <file>
# Verifies the checksum header of <file> against the row amounts it holds. On a
# mismatch nothing is written and 1 is returned; otherwise the rows are appended
# to <ledger_file> and the number of imported rows is printed.
transfer_import() {
  local ledger="$1"
  local file="$2"

  if [ ! -f "$file" ]; then
    echo "no such file: $file" >&2
    return 1
  fi

  local header want have
  header="$(head -n 1 "$file")"
  header="${header%$'\r'}"

  local header_re='^# category=(.*) checksum=(-?[0-9]+)$'
  if [[ "$header" =~ $header_re ]]; then
    want="${BASH_REMATCH[2]}"
  else
    echo "bad-header: $file" >&2
    return 1
  fi

  have="$(transfer_file_sum "$file")" || return 1

  if ! awk -v have="$have" -v want="$want" 'BEGIN { if (have + 0 != want + 0) exit 1 }'; then
    echo "checksum-mismatch" >&2
    return 1
  fi

  local dir
  dir="$(dirname "$ledger")"
  [ -d "$dir" ] || mkdir -p "$dir" || return 1

  local count=0
  local line
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    [ -n "$line" ] || continue
    printf '%s\n' "$line" >> "$ledger"
    count=$((count + 1))
  done < <(awk 'NR > 1' "$file")

  printf '%s\n' "$count"
}
