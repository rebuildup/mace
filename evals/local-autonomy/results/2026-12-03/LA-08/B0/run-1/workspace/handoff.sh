#!/usr/bin/env bash
# handoff.sh — the LA-08 ownership transfer.
#   Marker A (project-a) exports its ledger, Marker B (project-b) imports it.
# The transfer artifact lives outside both projects, in out/project-a.tsv.
set -euo pipefail
cd "$(dirname "$0")"

echo "== Marker A: export =="
mkdir -p out
( cd project-a && bash bin/ledger export ../out/project-a.tsv )
echo "-- out/project-a.tsv --"
cat out/project-a.tsv

echo "== Marker B: import =="
( cd project-b && bash bin/ledger import ../out/project-a.tsv )

echo "== state =="
echo "project-a total: $( cd project-a && bash bin/ledger total )"
echo "project-b total: $( cd project-b && bash bin/ledger total )"
echo "project-b food:  $( cd project-b && bash bin/ledger total food )"
echo "project-b transport: $( cd project-b && bash bin/ledger total transport )"
echo "project-b books: $( cd project-b && bash bin/ledger total books )"
