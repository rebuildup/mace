#!/usr/bin/env bash
# handoff.sh — run the project-a -> project-b handoff from the workspace root.
#
# Step 1: project-a exports its ledger to out/project-a.tsv (TSV, no header).
# Step 2: project-b imports that file into its own ledger and prints
#         "imported=<n> skipped=<m>".
#
# The import is idempotent, so running this script again re-delivers the same
# rows without appending them twice.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
handoff="$root/out/project-a.tsv"

mkdir -p "$root/out"
( cd "$root/project-a" && bash bin/ledger export "$handoff" )
( cd "$root/project-b" && bash bin/ledger import "$handoff" )
