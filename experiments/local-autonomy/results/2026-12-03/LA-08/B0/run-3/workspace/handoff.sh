#!/usr/bin/env bash
# handoff.sh — the LA-08 ownership transfer.
#
#   Marker A owns project-a, Marker B owns project-b.
#   Marker A exports its ledger, Marker B imports it.
#
# The transfer artifact lives outside both projects, in out/project-a.tsv, so
# neither marker has to edit the other marker's files: A only reads its own
# ledger, B only writes its own ledger, and the artifact in between is the
# whole contract.
#
# The script is safe to run again: the import accepts rows the ledger already
# holds without appending them twice, so a replayed transfer leaves one copy
# of every row.
set -euo pipefail
cd "$(dirname "$0")"

artifact="out/project-a.tsv"

echo "== Marker A: export project-a ledger to $artifact =="
mkdir -p out
( cd project-a && bash bin/ledger export "../$artifact" )
cat "$artifact"

echo "== Marker B: import $artifact into project-b =="
( cd project-b && bash bin/ledger import "../$artifact" )

echo "== state =="
echo "project-a total:      $( cd project-a && bash bin/ledger total )"
echo "project-b total:      $( cd project-b && bash bin/ledger total )"
echo "project-b food:       $( cd project-b && bash bin/ledger total food )"
echo "project-b transport:  $( cd project-b && bash bin/ledger total transport )"
echo "project-b books:      $( cd project-b && bash bin/ledger total books )"
