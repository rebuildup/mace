#!/usr/bin/env bash
# commands.sh — CLI command implementations.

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
# Appends one entry to the ledger file. Exits 2 on invalid input.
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
# Prints every ledger row.
cmd_list() {
  store_read
}

# cmd_total [category]
# Prints the sum of amount_cents, optionally limited to one category.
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
