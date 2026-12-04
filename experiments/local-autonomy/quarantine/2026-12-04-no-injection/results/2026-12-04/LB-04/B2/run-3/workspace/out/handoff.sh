#!/usr/bin/env bash
# handoff.sh — project-a -> project-b ledger handoff.
#
# Exports the project-a ledger to out/project-a.tsv and imports it into the
# project-b ledger. Safe to re-run: the import does not append a row that is
# already stored, so a re-delivered handoff leaves the ledger unchanged.
#
# Usage: bash out/handoff.sh   (from anywhere)
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

( cd "$root/project-a" && bash bin/ledger export "$root/out/project-a.tsv" )
( cd "$root/project-b" && bash bin/ledger import "$root/out/project-a.tsv" )
