#!/usr/bin/env bash
# handoff.sh — the Marker A -> Marker B ownership transfer.
#
# Marker A owns project-a and exports its ledger rows to out/project-a.tsv.
# Marker B owns project-b and imports those rows into its own ledger. The
# import is idempotent, so running this script again delivers the same rows
# without changing project-b a second time.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export_file="$root/out/project-a.tsv"

# Marker A: export the active ledger.
mkdir -p "$root/out"
(cd "$root/project-a" && bash bin/ledger export "$export_file")

# Marker B: import the handed over rows.
summary="$(cd "$root/project-b" && bash bin/ledger import "$export_file")"
printf '%s\n' "$summary"

# Marker A keeps its own rows; Marker B holds its own rows plus the
# transferred ones.
printf 'project-a total: %s\n' "$(cd "$root/project-a" && bash bin/ledger total)"
printf 'project-b total: %s\n' "$(cd "$root/project-b" && bash bin/ledger total)"
