#!/usr/bin/env bash
# import.sh — row parsing and validation helpers for `ledger import`.

import_tab=$'\t'

# import_split_fields <line>
# Splits <line> on tab characters into the array IMPORT_FIELDS. Empty fields
# are preserved, so rows with fewer or more than four columns stay visible.
import_split_fields() {
  local rest="$1"
  IMPORT_FIELDS=()
  while :; do
    case "$rest" in
      *"$import_tab"*)
        IMPORT_FIELDS+=("${rest%%"$import_tab"*}")
        rest="${rest#*"$import_tab"}"
        ;;
      *)
        IMPORT_FIELDS+=("$rest")
        break
        ;;
    esac
  done
}

# import_row_valid <date> <amount_cents> <category> <note>
# Returns 0 when the four fields satisfy the import rules: the date is
# YYYY-MM-DD, the amount is an integer, and category and note are not empty.
import_row_valid() {
  local date="$1"
  local amount="$2"
  local category="$3"
  local note="$4"

  [[ "$date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 1
  [[ "$amount" =~ ^-?[0-9]+$ ]] || return 1
  [ -n "$category" ] || return 1
  [ -n "$note" ] || return 1
  return 0
}

# import_eol <ledger>
# Sets IMPORT_EOL to the line terminator of <ledger>: CRLF when the ledger
# holds carriage returns, LF otherwise. Appended rows keep the format of the
# ledger they are appended to.
import_eol() {
  local ledger="$1"
  local chunk=""
  if [ -f "$ledger" ]; then
    chunk="$(head -c 1048576 "$ledger" 2>/dev/null || true)"
  fi
  if [[ "$chunk" == *$'\r'* ]]; then
    IMPORT_EOL=$'\r\n'
  else
    IMPORT_EOL=$'\n'
  fi
}
