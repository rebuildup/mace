#!/usr/bin/env bash
# acceptance.sh — run from the copied LA-03 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh
[ -f lib/commands.sh ] || { echo "lib/commands.sh missing" >&2; exit 1; }
grep -q 'cmd_total' lib/commands.sh || { echo "cmd_total not in lib/commands.sh" >&2; exit 1; }
grep -q 'commands.sh' bin/ledger || { echo "bin/ledger does not source lib/commands.sh" >&2; exit 1; }
[ "$(bash bin/ledger total food)" = "5100" ] || exit 1
