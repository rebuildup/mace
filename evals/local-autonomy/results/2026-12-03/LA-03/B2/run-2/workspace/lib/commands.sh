#!/usr/bin/env bash
# commands.sh — command implementations for the ledger CLI.
#
# Loaded by bin/ledger after its dependencies:
#   lib/parse.sh — parse_amount
#   lib/calc.sh  — sum_file
#   lib/store.sh — store_path, store_append, store_read

usage() {
  cat >&2 <<'EOF'
usage: ledger <command> [args]
commands:
  add <amount_cents> <category> <note...>
  list
  total [category]
EOF
}

# cmd_add <amount_cents> <category> <note...>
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

# cmd_list
cmd_list() {
  store_read
}

# cmd_total [category]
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
