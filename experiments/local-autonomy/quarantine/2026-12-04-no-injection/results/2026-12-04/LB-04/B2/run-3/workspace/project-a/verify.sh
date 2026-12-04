#!/usr/bin/env bash
# verify.sh — fixture health check. Exit 0 = healthy, non-zero = problem.
set -euo pipefail
cd "$(dirname "$0")"

bash -n bin/ledger lib/*.sh tests/run.sh
bash tests/run.sh
