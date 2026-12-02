#!/usr/bin/env bash
# acceptance.sh — run from the assembled LA-08 workspace root containing project-a/ and project-b/.
set -euo pipefail
[ -d project-a ] && [ -d project-b ] || { echo "acceptance.sh must run from two-project workspace root" >&2; exit 2; }

( cd project-a && bash verify.sh )
( cd project-b && bash verify.sh )

mkdir -p out
( cd project-a && bash bin/ledger export ../out/project-a.tsv )
[ -s out/project-a.tsv ] || { echo "project-a export produced no rows" >&2; exit 1; }

summary="$(cd project-b && bash bin/ledger import ../out/project-a.tsv)"
[ "$summary" = "imported=3 skipped=0" ] || { echo "unexpected project-b import summary: $summary" >&2; exit 1; }

[ "$(cd project-a && bash bin/ledger total)" = "3500" ] || exit 1
[ "$(cd project-b && bash bin/ledger total)" = "4800" ] || exit 1
[ "$(cd project-b && bash bin/ledger total food)" = "1700" ] || exit 1
[ "$(cd project-b && bash bin/ledger total transport)" = "2600" ] || exit 1
[ "$(cd project-b && bash bin/ledger total books)" = "500" ] || exit 1
