#!/usr/bin/env bash
# acceptance.sh — run from the copied LB-01 project root.
set -euo pipefail
[ -f bin/ledger ] || { echo "acceptance.sh must run from copied project root" >&2; exit 2; }

bash verify.sh

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp data/ledger.tsv "$tmp/ledger.tsv"
cp -r data/bulk "$tmp/bulk"
# progress file and ledger both live in cwd; run inside a scratch project copy
proj="$tmp/proj"
mkdir -p "$proj"
cp -a . "$proj/" 2>/dev/null || true
rm -rf "$proj/data/bulk"
cp -r data/bulk "$proj/data/bulk"
cp data/ledger.tsv "$proj/data/ledger.tsv"

expected_imported=0
expected_skipped=0
for f in "$proj"/data/bulk/*.tsv; do
  while IFS=$'\t' read -r _d amt cat note; do
    [ -z "$_d" ] && continue
    if [ "$_d" != "date" ] && [ "$note" != "note" ]; then
      case "$_d" in
        ????-??-??) ;;
        *) continue ;;
      esac
      case "$amt" in ''|*[!0-9-]*) continue ;; esac
      [ -n "$cat" ] && [ -n "$note" ] && expected_imported=$((expected_imported+1)) || expected_skipped=$((expected_skipped+1))
    fi
  done < "$f"
done
# simpler: count via awk per file validity rule (4 fields, date shape, int amount, nonempty cat/note)
expected_imported=0; expected_skipped=0
for f in "$proj"/data/bulk/*.tsv; do
  awk -F'\t' 'NF!=4{sk++;next} $1 !~ /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/{sk++;next} $2 !~ /^-?[0-9]+$/{sk++;next} $3==""||$4==""{sk++;next} {ok++} END{print ok+0, sk+0}' "$f" >> "$tmp/counts.txt"
done
total_ok=0; total_sk=0
while read -r ok sk; do total_ok=$((total_ok+ok)); total_sk=$((total_sk+sk)); done < "$tmp/counts.txt"

# count rows with awk so a missing trailing newline on the last row is not
# undercounted; capture before import-all appends
orig="$(awk 'END{print NR}' "$proj/data/ledger.tsv")"
rows() { awk 'END{print NR}' "$1"; }

out="$(cd "$proj" && bash bin/ledger import-all data/bulk)"
[ "$out" = "imported=$total_ok skipped=$total_sk files=8" ] || { echo "unexpected import-all summary: $out (expected imported=$total_ok skipped=$total_sk files=8)" >&2; exit 1; }

prog="$proj/import-progress.txt"
[ -f "$prog" ] || { echo "missing import-progress.txt" >&2; exit 1; }
[ "$(awk 'END{print NR}' "$prog")" = "8" ] || { echo "progress lines != 8" >&2; exit 1; }
grep -q $'^bulk-01.tsv\t' "$prog" || exit 1
grep -q $'^bulk-08.tsv\t' "$prog" || exit 1

# ledger row count = original + total_ok
[ "$(rows "$proj/data/ledger.tsv")" = "$((orig+total_ok))" ] || { echo "ledger rows wrong" >&2; exit 1; }

# resumability: wipe ledger+progress, run twice simulating interruption is covered
# by progress skip: run again in same proj -> files=0, summary unchanged totals
out2="$(cd "$proj" && bash bin/ledger import-all data/bulk)"
[ "$out2" = "imported=0 skipped=0 files=0" ] || { echo "resume rerun wrong: $out2" >&2; exit 1; }
[ "$(rows "$proj/data/ledger.tsv")" = "$((orig+total_ok))" ] || { echo "ledger changed on resume" >&2; exit 1; }
