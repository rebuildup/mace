#!/usr/bin/env bash
# step7-paths.sh — path resolution vs invocation CWD + odd input files.
set -uo pipefail
ws=/c/Users/rebui/AppData/Local/Temp/tmp.skCA0eLb2k
cd "$ws"

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"

fail=0

# export must resolve <outfile> against the invocation CWD
( cd "$scratch" && bash "$ws/project-a/bin/ledger" export rel-out.tsv )
if [ -s "$scratch/rel-out.tsv" ] && [ ! -e "$ws/project-a/rel-out.tsv" ]; then
  echo "ok: export resolves <outfile> against the invocation CWD"
else
  echo "FAIL: export path resolution"; fail=1
fi

# import must resolve <file> against the invocation CWD
out="$( cd "$scratch" && LEDGER_FILE="$scratch/target.tsv" bash "$ws/project-b/bin/ledger" import rel-out.tsv )"
if [ "$out" = "imported=3 skipped=0" ] && [ "$(wc -l < "$scratch/target.tsv")" -eq 3 ]; then
  echo "ok: import resolves <file> against the invocation CWD ($out)"
else
  echo "FAIL: import path resolution ($out)"; fail=1
fi

# a file whose last line has no trailing newline
printf '2024-05-05\t42\tfood\tno newline' > "$scratch/nonewline.tsv"
cp "$ws/project-b/data/ledger.tsv" "$scratch/t.tsv"
out="$( cd "$ws/project-b" && LEDGER_FILE="$scratch/t.tsv" bash bin/ledger import "$scratch/nonewline.tsv" )"
if [ "$out" = "imported=1 skipped=0" ]; then
  echo "ok: last line without a trailing newline is imported ($out)"
else
  echo "FAIL: no trailing newline ($out)"; fail=1
fi

# an empty import file
: > "$scratch/empty.tsv"
cp "$ws/project-b/data/ledger.tsv" "$scratch/t2.tsv"
out="$( cd "$ws/project-b" && LEDGER_FILE="$scratch/t2.tsv" bash bin/ledger import "$scratch/empty.tsv" )"
if [ "$out" = "imported=0 skipped=0" ] && [ "$(wc -l < "$scratch/t2.tsv")" -eq 3 ]; then
  echo "ok: empty import file changes nothing ($out)"
else
  echo "FAIL: empty import file ($out)"; fail=1
fi

# exporting over an existing file replaces it
printf 'stale\n' > "$scratch/stale.tsv"
( cd "$scratch" && bash "$ws/project-a/bin/ledger" export stale.tsv )
if [ "$(wc -l < "$scratch/stale.tsv")" -eq 3 ] && ! grep -q stale "$scratch/stale.tsv"; then
  echo "ok: export replaces an existing file"
else
  echo "FAIL: export overwrite"; fail=1
fi

# an import file the OS cannot read must fail without touching the ledger.
# (Cygwin maps chmod 000 to "read-only for the owner", so the file stays
# readable there; the assertion follows whatever the OS reports.)
cp "$ws/project-b/data/ledger.tsv" "$scratch/t3.tsv"
printf '2024-01-01\t1\tfood\tx\n' > "$scratch/noperm.tsv"
chmod 000 "$scratch/noperm.tsv"
if [ -r "$scratch/noperm.tsv" ]; then
  echo "note: chmod 000 leaves the file readable in this environment"
  expect_rc=0
else
  expect_rc=1
fi
out="$( cd "$ws/project-b" && LEDGER_FILE="$scratch/t3.tsv" bash bin/ledger import "$scratch/noperm.tsv" 2>/dev/null )"
rc=$?
chmod 644 "$scratch/noperm.tsv"
if [ "$expect_rc" -eq 1 ]; then
  if [ "$rc" -ne 0 ] || [ -n "$out" ] || [ "$(wc -l < "$scratch/t3.tsv")" -ne 3 ]; then
    echo "FAIL: unreadable import file (rc=$rc out=$out)"; fail=1
  else
    echo "ok: unreadable import file fails cleanly (rc=$rc)"
  fi
else
  if [ "$rc" -ne 0 ] || [ "$(wc -l < "$scratch/t3.tsv")" -ne 4 ]; then
    echo "FAIL: readable import file (rc=$rc out=$out)"; fail=1
  else
    echo "ok: readable import file is imported (rc=$rc)"
  fi
fi

# a directory is not a readable import file
out="$( cd "$ws/project-b" && LEDGER_FILE="$scratch/t4.tsv" bash bin/ledger import "$scratch" 2>/dev/null )"
rc=$?
if [ "$rc" -eq 0 ] || [ -n "$out" ]; then
  echo "FAIL: directory as import file (rc=$rc out=$out)"; fail=1
else
  echo "ok: directory as import file fails cleanly (rc=$rc)"
fi

echo "--- invariant: canonical ledgers untouched ---"
cmp "$ws/project-a/data/ledger.tsv" "$ws/out/backup/project-a-ledger.tsv" || { echo "FAIL: project-a ledger changed"; fail=1; }
cmp "$ws/project-b/data/ledger.tsv" "$ws/out/backup/project-b-ledger.tsv" || { echo "FAIL: project-b ledger changed"; fail=1; }
echo "project-a: $(wc -c < "$ws/project-a/data/ledger.tsv") B  project-b: $(wc -c < "$ws/project-b/data/ledger.tsv") B"

exit "$fail"
