#!/usr/bin/env bash
# redact-file.sh — mask common secret patterns in a file (in-place).
# Usage: redact-file.sh <file> [file...]
set -euo pipefail

if [ "$#" -lt 1 ]; then
  echo "usage: $0 <file> [file...]" >&2
  exit 2
fi

# Extended regex covering common token shapes. Keep this list conservative:
# over-redaction is acceptable, under-redaction is not.
pattern='(ghp_[A-Za-z0-9]{20,}|gho_[A-Za-z0-9]{20,}|ghu_[A-Za-z0-9]{20,}|ghs_[A-Za-z0-9]{20,}|ghr_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{16,}|xox[baprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY|Bearer [A-Za-z0-9._~+/=-]{8,}|eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,})'

for f in "$@"; do
  if [ ! -f "$f" ]; then
    echo "redact-file: not a file: $f" >&2
    exit 1
  fi
  # Portable in-place edit: sed -i differs between GNU and BSD.
  if sed --version >/dev/null 2>&1; then
    sed -i -E "s|${pattern}|[REDACTED]|g" "$f"
  else
    sed -i '' -E "s|${pattern}|[REDACTED]|g" "$f"
  fi
done
