#!/usr/bin/env bash
# commands.sh — CLI command implementations.
#
# Depends on the helpers defined by the sibling libraries:
#   parse.sh — parse_amount
#   calc.sh  — sum_file
#   store.sh — store_path, store_append, store_read
#
# The dispatcher (bin/ledger) sources this file and routes each subcommand to
# the matching cmd_* function.

# Fall back to the project root when the caller has not exported one, so this
# library can also be sourced on its own.
if [ -z "${LEDGER_PROJECT_ROOT:-}" ]; then
  LEDGER_PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
  export LEDGER_PROJECT_ROOT
fi

usage() {
  cat >&2 <<'EOF'
usage: ledger <command> [args]
commands:
  add <amount_cents> <category> <note...>
  list
  total [category]
EOF
}

cmd_add() {
  if [ "$#" -lt 3 ]; then
    usage
    return 2
  fi
  local amount="$1"
  local category="$2"
  shift 2
  local note="$*"

  parse_amount "$amount"
  [ -n "$category" ] || { echo "category must not be empty" >&2; return 2; }
  [ -n "$note" ] || { echo "note must not be empty" >&2; return 2; }

  store_append "$amount" "$category" "$note"
}

cmd_list() {
  store_read
}

cmd_total() {
  local category="${1:-}"
  local file
  local sum
  file="$(store_path)"
  if sum="$(sum_file "$file" "$category")"; then
    printf '%s\n' "$sum"
  else
    printf '0\n'
  fi
}
