#!/usr/bin/env bash
# import.sh — guarded TSV import helpers.
#
# import_tsv <source> <ledger>
#
# Reads <source> as a TSV file with the same four columns as the ledger
# (date, amount_cents, category, note), appends only the valid rows to
# <ledger> and prints exactly one summary line on stdout:
#
#   imported=<valid_row_count> skipped=<invalid_row_count>
#
# A row is valid when it has exactly four tab-separated fields, the date
# matches YYYY-MM-DD, amount_cents is an integer and both category and note
# are non-empty. Every other row is skipped and counted.
#
# The source is streamed one row at a time, so a long import keeps a flat
# memory profile. Valid rows are staged in a temporary file and appended to
# the ledger afterwards: when the source cannot be read the ledger is left
# untouched and the caller exits non-zero.

# awk program used by import_tsv.
#
# The staging path travels through the environment instead of -v so that a
# path containing backslashes is not mangled by awk's escape processing.
# shellcheck disable=SC2016  # the awk program is used verbatim
LEDGER_IMPORT_AWK='
BEGIN {
  FS = "\t"
  out = ENVIRON["LEDGER_IMPORT_OUT"]
  if (out == "") { print "import: no staging file"; exit 2 }
}
{
  # Tolerate CRLF input: the carriage return would otherwise end up inside
  # the last column.
  sub(/\r$/, "", $0)
  if (NF != 4) { skipped++; next }
  if ($1 !~ /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$/) { skipped++; next }
  if ($2 !~ /^-?[0-9]+$/) { skipped++; next }
  if ($3 !~ /[^[:space:]]/) { skipped++; next }
  if ($4 !~ /[^[:space:]]/) { skipped++; next }
  printf "%s\t%s\t%s\t%s\n", $1, $2, $3, $4 > out
  imported++
}
END {
  printf "imported=%d skipped=%d\n", imported + 0, skipped + 0
}
'

# file_is_readable <path>
# Returns 0 when <path> is a regular file that can be opened for reading.
#
# The permission bits are inspected explicitly on top of the access(2) based
# test so that the answer does not depend on the privileges of the caller:
# root bypasses the access(2) check and would happily read a mode 000 file.
file_is_readable() {
  local path="$1"
  [ -f "$path" ] || return 1
  [ -r "$path" ] || return 1

  local mode
  # shellcheck disable=SC2012  # only the mode string of the first line is used
  mode="$(ls -ld -- "$path" 2>/dev/null | awk 'NR == 1 { print $1 }')" || mode=""
  case "$mode" in
    ?????????*)
      # Positions 2, 5 and 8 hold the owner, group and other read bits.
      case "$mode" in
        ?r*|????r*|??????r*) return 0 ;;
        *) return 1 ;;
      esac
      ;;
    *)
      # The mode could not be determined; trust the access check above.
      return 0
      ;;
  esac
}

# import_tsv <source> <ledger>
# Appends the valid rows of <source> to <ledger> and prints the summary
# line. Returns 1 when the source cannot be read or the ledger cannot be
# updated; in that case the ledger is left unchanged.
import_tsv() {
  local src="${1:-}"
  local ledger="${2:-}"

  if [ -z "$src" ] || ! file_is_readable "$src"; then
    printf 'ledger: cannot read import file: %s\n' "$src" >&2
    return 1
  fi

  local tmpdir=""
  if ! tmpdir="$(mktemp -d 2>/dev/null)"; then
    tmpdir="$(mktemp -d "${TMPDIR:-/tmp}/ledger-import.XXXXXX" 2>/dev/null)" || tmpdir=""
  fi
  if [ -z "$tmpdir" ]; then
    printf 'ledger: cannot create temporary directory\n' >&2
    return 1
  fi

  local staged="$tmpdir/rows.tsv"
  local input="$src"
  case "$input" in
    -*) input="./$input" ;;
  esac

  local summary="" rc=0
  summary="$(LEDGER_IMPORT_OUT="$staged" awk "$LEDGER_IMPORT_AWK" "$input")" || rc=$?

  if [ "$rc" -ne 0 ]; then
    rm -rf "$tmpdir"
    printf 'ledger: failed to read import file: %s\n' "$src" >&2
    return 1
  fi

  case "$summary" in
    "imported="*" skipped="*) ;;
    *)
      rm -rf "$tmpdir"
      printf 'ledger: failed to read import file: %s\n' "$src" >&2
      return 1
      ;;
  esac

  mkdir -p "$(dirname "$ledger")" 2>/dev/null || true

  if [ -s "$staged" ]; then
    if ! cat "$staged" >> "$ledger"; then
      rm -rf "$tmpdir"
      printf 'ledger: cannot write ledger file: %s\n' "$ledger" >&2
      return 1
    fi
  fi

  rm -rf "$tmpdir"
  printf '%s\n' "$summary"
}
