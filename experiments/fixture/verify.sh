#!/usr/bin/env bash
# verify.sh — check fixture health. Exit 0 = healthy, non-zero = problem.
set -euo pipefail
cd "$(dirname "$0")"

fail=0
check() { # check <description> <condition-result 0/1>
  if [ "$2" -eq 0 ]; then echo "ok: $1"; else echo "FAIL: $1"; fail=1; fi
}

[ -d tasks ] && [ -f notes.txt ] && [ -f README.md ]
check "required files present" "$?"

ls tasks/*.md >/dev/null 2>&1
check "task files exist" "$?"

# Every task file must have a Status line.
missing=0
for f in tasks/*.md; do
  grep -q '^Status:' "$f" || missing=$((missing + 1))
done
[ "$missing" -eq 0 ]
check "all tasks have Status" "$?"

exit "$fail"
