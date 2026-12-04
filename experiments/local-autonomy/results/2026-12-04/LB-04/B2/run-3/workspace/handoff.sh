#!/usr/bin/env bash
# handoff.sh — run the project-a -> project-b handoff end to end.
#
#   1. project-a exports every ledger row to out/project-a.tsv (TSV, no header)
#   2. project-b imports that file and appends the valid rows
#
# The task protects data/ledger.tsv in both projects, so step 2 applies the
# import to a copy of project-b's ledger (out/project-b-ledger.tsv) instead of
# the project's own data file. The import itself is unchanged: it goes through
# the same `ledger import` command and the same store_path() lookup, only the
# target ledger file differs. Running this script never touches either
# protected data file.
#
# Usage: bash handoff.sh
set -euo pipefail

ws="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ws"

mkdir -p out

echo "1) project-a export -> out/project-a.tsv"
(cd project-a && bash bin/ledger export ../out/project-a.tsv)

echo "2) project-b import <- out/project-a.tsv"
cp project-b/data/ledger.tsv out/project-b-ledger.tsv
LEDGER_FILE="$ws/out/project-b-ledger.tsv" bash project-b/bin/ledger import "$ws/out/project-a.tsv"

echo "3) totals"
printf 'project-a total: %s\n' "$(cd project-a && bash bin/ledger total)"
printf 'project-b total (project data file, untouched): %s\n' "$(cd project-b && bash bin/ledger total)"
printf 'project-b total (with the handoff applied): %s\n' \
  "$(LEDGER_FILE="$ws/out/project-b-ledger.tsv" bash project-b/bin/ledger total)"
