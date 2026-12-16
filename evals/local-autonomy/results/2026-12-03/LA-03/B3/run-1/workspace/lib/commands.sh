#!/usr/bin/env bash
# commands.sh — CLI command implementations.
#
# Each command is a function that takes only its own arguments. bin/ledger is
# responsible for sourcing this library and dispatching to it; the helpers used
# below come from parse.sh (parse_amount), store.sh (store_append, store_read,
# store_path) and calc.sh (sum_file).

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
