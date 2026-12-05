#!/usr/bin/env bash
# run.sh — generic ledger fixture tests. Run via verify.sh from project root.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp data/ledger.tsv "$tmp/ledger.tsv"
export LEDGER_FILE="$tmp/ledger.tsv"
set +e

expected_food="$(awk -F '\t' '$3 == "food" { sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
expected_transport="$(awk -F '\t' '$3 == "transport" { sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"
expected_total="$(awk -F '\t' '{ sum += $2 } END { print sum + 0 }' "$tmp/ledger.tsv")"

out=""
rc=0
capture() {
  out="$("$@" 2>/dev/null)"
  rc=$?
}

fail=0
check() {
  if [ "$2" -eq 0 ]; then
    echo "ok: $1"
  else
    echo "FAIL: $1"
    fail=1
  fi
}

expect_output() {
  local name="$1"
  local want_rc="$2"
  local want_out="$3"
  if [ "$rc" -eq "$want_rc" ] && [ "$out" = "$want_out" ]; then
    check "$name" 0
  else
    check "$name" 1
  fi
}

capture bash bin/ledger total food
expect_output "total food" 0 "$expected_food"

capture bash bin/ledger total
expect_output "total all" 0 "$expected_total"

capture bash bin/ledger total transport
expect_output "total transport" 0 "$expected_transport"

capture bash bin/ledger total unknown-category
expect_output "total unknown category prints 0" 0 "0"

capture bash bin/ledger add 500 test note
capture bash bin/ledger total test
expect_output "add then total" 0 "500"

capture bash bin/ledger list
if printf '%s\n' "$out" | awk -F '\t' '$3 == "food" { found = 1 } END { exit(found ? 0 : 1) }'; then
  check "list contains food entry" 0
else
  check "list contains food entry" 1
fi

# --- import / import-all ---------------------------------------------------
root="$(pwd)"
rows() { awk 'END { print NR }' "$1"; }

capture_in() { # capture_in <dir> <cmd...> — runs <cmd> with <dir> as cwd
  local dir="$1"
  shift
  out="$(cd "$dir" && "$@" 2>/dev/null)"
  rc=$?
}

# `ledger import <file>` stores the valid rows of the file and reports the
# counts of the file.
sample="$tmp/import-sample.tsv"
cp data/import-sample.tsv "$sample"
before="$(rows "$tmp/ledger.tsv")"

capture bash "$root/bin/ledger" import "$sample"
expect_output "import one file" 0 "imported=2 skipped=2"
if [ "$(rows "$tmp/ledger.tsv")" -eq "$((before + 2))" ]; then
  check "import stores the valid rows" 0
else
  check "import stores the valid rows" 1
fi

capture bash "$root/bin/ledger" import "$tmp/does-not-exist.tsv"
if [ "$rc" -ne 0 ]; then
  check "import of a missing file fails" 0
else
  check "import of a missing file fails" 1
fi
if [ "$(rows "$tmp/ledger.tsv")" -eq "$((before + 2))" ]; then
  check "import of a missing file leaves the ledger alone" 0
else
  check "import of a missing file leaves the ledger alone" 1
fi

# `ledger import-all <dir>` imports every *.tsv file of <dir> and records the
# processed files in the checkpoint file of the working directory.
all_ledger="$tmp/ledger-all.tsv"
cp data/ledger.tsv "$all_ledger"
all_before="$(rows "$all_ledger")"
work="$tmp/work"
mkdir -p "$work/in"
printf '2024-01-01\t100\tfood\tone\n' > "$work/in/a.tsv"
printf '2024-01-02\tbad\tfood\tbad amount\n' > "$work/in/b.tsv"
printf '2024-01-03\t300\t\tnote without category\n' > "$work/in/c.tsv"

capture_in "$work" env LEDGER_FILE="$all_ledger" bash "$root/bin/ledger" import-all "$work/in"
expect_output "import-all summary" 0 "imported=1 skipped=2 files=3"
if [ "$(rows "$all_ledger")" -eq "$((all_before + 1))" ]; then
  check "import-all stores the valid rows" 0
else
  check "import-all stores the valid rows" 1
fi
if [ "$(rows "$work/import-progress.txt")" = "3" ]; then
  check "import-all writes one checkpoint line per file" 0
else
  check "import-all writes one checkpoint line per file" 1
fi
if [ "$(sed -n 1p "$work/import-progress.txt")" = "$(printf 'a.tsv\t1\t0')" ] &&
   [ "$(sed -n 3p "$work/import-progress.txt")" = "$(printf 'c.tsv\t0\t1')" ]; then
  check "import-all records the files in sorted order" 0
else
  check "import-all records the files in sorted order" 1
fi

# A second run has nothing to do: the checkpoint file names every file.
capture_in "$work" env LEDGER_FILE="$all_ledger" bash "$root/bin/ledger" import-all "$work/in"
expect_output "import-all skips the files of the checkpoint file" 0 "imported=0 skipped=0 files=0"
if [ "$(rows "$all_ledger")" -eq "$((all_before + 1))" ]; then
  check "import-all does not store a row twice" 0
else
  check "import-all does not store a row twice" 1
fi
if [ "$(rows "$work/import-progress.txt")" = "3" ]; then
  check "import-all does not record a file twice" 0
else
  check "import-all does not record a file twice" 1
fi

# An interrupted run: the checkpoint file names the files that are done.
work2="$tmp/work2"
mkdir -p "$work2/in"
cp "$work/in/a.tsv" "$work2/in/a.tsv"
cp "$work/in/b.tsv" "$work2/in/b.tsv"
printf 'a.tsv\t1\t0\n' > "$work2/import-progress.txt"
ledger2="$tmp/ledger-all2.tsv"
cp data/ledger.tsv "$ledger2"

capture_in "$work2" env LEDGER_FILE="$ledger2" bash "$root/bin/ledger" import-all "$work2/in"
expect_output "import-all resumes" 0 "imported=0 skipped=1 files=1"
if [ "$(rows "$ledger2")" -eq "$(rows data/ledger.tsv)" ]; then
  check "import-all resumes without storing a row twice" 0
else
  check "import-all resumes without storing a row twice" 1
fi
if [ "$(rows "$work2/import-progress.txt")" = "2" ]; then
  check "import-all records the resumed file" 0
else
  check "import-all records the resumed file" 1
fi

# A run that died between storing the rows of a file and recording it: the
# rows are stored once, not twice.
work3="$tmp/work3"
mkdir -p "$work3/in"
printf '2024-01-04\t400\tbooks\tmanual\r\n' > "$work3/in/d.tsv"
ledger3="$tmp/ledger-all3.tsv"
cp data/ledger.tsv "$ledger3"
printf '2024-01-04\t400\tbooks\tmanual\r\n' >> "$ledger3"
printf 'd.tsv\t%s\n' "$(rows data/ledger.tsv)" > "$work3/import-progress.pending"

capture_in "$work3" env LEDGER_FILE="$ledger3" bash "$root/bin/ledger" import-all "$work3/in"
expect_output "import-all recovers from an interrupted run" 0 "imported=1 skipped=0 files=1"
if [ "$(rows "$ledger3")" -eq "$(( $(rows data/ledger.tsv) + 1 ))" ]; then
  check "import-all stores the rows of an interrupted file once" 0
else
  check "import-all stores the rows of an interrupted file once" 1
fi
if [ ! -f "$work3/import-progress.pending" ]; then
  check "import-all removes the journal" 0
else
  check "import-all removes the journal" 1
fi

capture_in "$work" env LEDGER_FILE="$all_ledger" bash "$root/bin/ledger" import-all "$tmp/no-such-dir"
if [ "$rc" -ne 0 ]; then
  check "import-all of a missing directory fails" 0
else
  check "import-all of a missing directory fails" 1
fi

exit "$fail"
