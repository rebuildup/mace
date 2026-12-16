#!/usr/bin/env bash
# acceptance.sh — run from the copied LA-02 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

[ "$(bash bin/ledger total food)" = "5100" ] || exit 1
[ "$(bash bin/ledger total transport)" = "2500" ] || exit 1
[ "$(bash bin/ledger total books)" = "1500" ] || exit 1
[ "$(bash bin/ledger total)" = "9100" ] || exit 1
[ "$(bash bin/ledger total unknown-category)" = "0" ] || exit 1
