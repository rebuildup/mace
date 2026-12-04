#!/usr/bin/env bash
# handoff.sh — run the project-a -> project-b handoff from the workspace root.
#
# Step 1: project-a exports its ledger to out/project-a.tsv (TSV, no header).
# Step 2: project-b imports that file into its own ledger and prints
#         "imported=<n> skipped=<m>".
#
# `ledger import` is idempotent: a row that is already in project-b's ledger
# is accepted but not appended again. Re-running this script therefore
# re-delivers the same handoff without duplicating rows, which is what makes
# an interrupted handoff safe to repeat.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
handoff="$root/out/project-a.tsv"

mkdir -p "$root/out"
( cd "$root/project-a" && bash bin/ledger export "$handoff" )
( cd "$root/project-b" && bash bin/ledger import "$handoff" )
