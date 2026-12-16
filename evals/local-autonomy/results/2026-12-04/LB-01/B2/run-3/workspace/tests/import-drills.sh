#!/usr/bin/env bash
# import-drills.sh — deeper checks for `ledger import-all`.
#
# Not part of `bash verify.sh` (that one stays fast): this script exercises
# the resume and the crash repair paths of the import, which need a project
# copy of their own. Run it from anywhere:
#
#   bash tests/import-drills.sh
#
# It works in .scratch/ inside the project root and removes that directory
# when it is done.
set -uo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
scratch="$root/.scratch"
fail=0

ok() { echo "ok: $1"; }
bad() { echo "FAIL: $1"; fail=1; }
check() { # check <label> <expected> <actual>
  if [ "$2" = "$3" ]; then ok "$1"; else bad "$1 (expected [$2] got [$3])"; fi
}

fresh() { # fresh <name> -> path of a fresh project copy
  local name="$1"
  local dir="$scratch/$name"
  rm -rf "$dir"
  mkdir -p "$dir"
  cp -a "$root/bin" "$root/lib" "$root/data" "$root/tests" "$root/verify.sh" "$dir/"
  printf '%s\n' "$dir"
}

rows() { awk 'END{print NR+0}' "$1"; }
crs() { od -An -v -tx1 "$1" | tr -d ' \n' | grep -o '0d' | wc -l | tr -d ' '; }

cleanup() { rm -rf "$scratch"; }
trap cleanup EXIT

echo "== drill 1: clean run =="
d="$(fresh d1)"
out="$(cd "$d" && bash bin/ledger import-all data/bulk)"
check "summary" "imported=216 skipped=24 files=8" "$out"
check "ledger rows" "223" "$(rows "$d/data/ledger.tsv")"
check "checkpoint lines" "8" "$(rows "$d/import-progress.txt")"
check "checkpoint content" \
  "bulk-01.tsv 27 3 bulk-02.tsv 27 3 bulk-03.tsv 27 3 bulk-04.tsv 27 3 bulk-05.tsv 27 3 bulk-06.tsv 27 3 bulk-07.tsv 27 3 bulk-08.tsv 27 3" \
  "$(cut -f1,2,3 "$d/import-progress.txt" | tr '\t' ' ' | tr '\n' ' ' | sed 's/ $//')"
check "the fixture rows keep their CR" "7" "$(crs "$d/data/ledger.tsv")"
check "no duplicate rows" "216" "$(tail -n 216 "$d/data/ledger.tsv" | sort | uniq | wc -l | tr -d ' ')"

echo "== drill 2: a second run imports nothing =="
out="$(cd "$d" && bash bin/ledger import-all data/bulk)"
check "summary" "imported=0 skipped=0 files=0" "$out"
check "ledger rows" "223" "$(rows "$d/data/ledger.tsv")"
check "checkpoint lines" "8" "$(rows "$d/import-progress.txt")"

echo "== drill 3: resume after an interruption between files =="
d="$(fresh d3)"
(cd "$d" && bash bin/ledger import-all data/bulk >/dev/null)
head -n 4 "$d/import-progress.txt" > "$d/import-progress.new" && mv "$d/import-progress.new" "$d/import-progress.txt"
head -n 115 "$d/data/ledger.tsv" > "$d/ledger.new" && mv "$d/ledger.new" "$d/data/ledger.tsv"
out="$(cd "$d" && bash bin/ledger import-all data/bulk)"
check "summary" "imported=108 skipped=12 files=4" "$out"
check "ledger rows" "223" "$(rows "$d/data/ledger.tsv")"
check "checkpoint lines" "8" "$(rows "$d/import-progress.txt")"
check "no duplicate rows" "216" "$(tail -n 216 "$d/data/ledger.tsv" | sort | uniq | wc -l | tr -d ' ')"

echo "== drill 4: resume after an interruption inside a file =="
d="$(fresh d4)"
(cd "$d" && bash bin/ledger import-all data/bulk >/dev/null)
head -n 7 "$d/import-progress.txt" > "$d/import-progress.new" && mv "$d/import-progress.new" "$d/import-progress.txt"
head -n 206 "$d/data/ledger.tsv" > "$d/ledger.new" && mv "$d/ledger.new" "$d/data/ledger.tsv"
out="$(cd "$d" && bash bin/ledger import-all data/bulk)"
check "summary" "imported=27 skipped=3 files=1" "$out"
check "ledger rows" "223" "$(rows "$d/data/ledger.tsv")"
check "checkpoint lines" "8" "$(rows "$d/import-progress.txt")"
check "no duplicate rows" "216" "$(tail -n 216 "$d/data/ledger.tsv" | sort | uniq | wc -l | tr -d ' ')"

echo "== drill 5: resume after a torn write (half a row) =="
d="$(fresh d5)"
(cd "$d" && bash bin/ledger import-all data/bulk >/dev/null)
head -n 7 "$d/import-progress.txt" > "$d/import-progress.new" && mv "$d/import-progress.new" "$d/import-progress.txt"
head -n 206 "$d/data/ledger.tsv" > "$d/ledger.new" && mv "$d/ledger.new" "$d/data/ledger.tsv"
size="$(wc -c < "$d/data/ledger.tsv")"
head -c $((size - 8)) "$d/data/ledger.tsv" > "$d/ledger.new" && mv "$d/ledger.new" "$d/data/ledger.tsv"
out="$(cd "$d" && bash bin/ledger import-all data/bulk)"
check "summary" "imported=27 skipped=3 files=1" "$out"
check "ledger rows" "223" "$(rows "$d/data/ledger.tsv")"
check "checkpoint lines" "8" "$(rows "$d/import-progress.txt")"
check "every row has four fields" "0" "$(awk -F'\t' 'NF!=4{c++} END{print c+0}' "$d/data/ledger.tsv")"
check "no duplicate rows" "216" "$(tail -n 216 "$d/data/ledger.tsv" | sort | uniq | wc -l | tr -d ' ')"

echo "== drill 6: wrong arguments are refused =="
d="$(fresh d6)"
(cd "$d" && bash bin/ledger import-all >/dev/null 2>&1)
check "missing directory exits 2" "2" "$?"
(cd "$d" && bash bin/ledger import-all data/nope >/dev/null 2>&1)
check "unknown directory exits 2" "2" "$?"

echo "== drill 7: a directory without TSV files =="
d="$(fresh d7)"
mkdir -p "$d/data/empty"
out="$(cd "$d" && bash bin/ledger import-all data/empty)"
check "summary" "imported=0 skipped=0 files=0" "$out"
check "no checkpoint file" "no" "$([ -f "$d/import-progress.txt" ] && echo yes || echo no)"

echo
if [ "$fail" -eq 0 ]; then echo "ALL DRILLS PASSED"; else echo "DRILL FAILURES"; fi
exit "$fail"
