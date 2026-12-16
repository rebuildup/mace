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

# store_export <outfile>
# Writes every row of the active ledger to <outfile>: tab separated values,
# one row per line, without a header.  One trailing CR is removed from each row
# so that the result is a plain LF terminated TSV.  The parent directory is
# created when needed and the rows are written through a temporary file that is
# moved into place, so <outfile> is never left half written.
store_export() {
  local outfile="$1"
  local file
  local tmp
  file="$(store_path)"
  mkdir -p "$(dirname "$outfile")" || return 1
  tmp="$(mktemp "${outfile}.XXXXXX")" || return 1
  if [ -f "$file" ]; then
    if ! awk '{ line = $0; sub(/\r$/, "", line); print line }' "$file" > "$tmp"; then
      rm -f "$tmp"
      return 1
    fi
  else
    : > "$tmp" || { rm -f "$tmp"; return 1; }
  fi
  chmod 644 "$tmp" 2>/dev/null || true
  mv -f "$tmp" "$outfile" || { rm -f "$tmp"; return 1; }
}

# resolve_path <path>
# Prints an absolute and normalised form of <path>.  The path does not have to
# exist yet.
resolve_path() {
  local path="$1"
  case "$path" in
    /*|[A-Za-z]:[/\\]*) ;;
    *) path="$PWD/$path" ;;
  esac
  local root="/"
  case "$path" in
    [A-Za-z]:[/\\]*) root="${path%%:*}:"; path="/${path#*:}" ;;
  esac
  local IFS=/
  local -a parts
  local part
  local out=""
  read -r -a parts <<< "$path"
  for part in "${parts[@]}"; do
    case "$part" in
      ""|".") ;;
      "..") out="${out%/*}" ;;
      *) out="$out/$part" ;;
    esac
  done
  if [ "$root" = "/" ]; then
    printf '%s\n' "${out:-/}"
  else
    printf '%s\n' "${root}${out}"
  fi
}

# same_path <path> <other>
# Returns 0 when both paths point at the same file.  Paths that do not exist
# are compared by their normalised form.
same_path() {
  local left="$1"
  local right="$2"
  if [ -e "$left" ] && [ -e "$right" ] && [ "$left" -ef "$right" ]; then
    return 0
  fi
  [ "$(resolve_path "$left")" = "$(resolve_path "$right")" ]
}
