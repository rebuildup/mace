# PLAN — LA-04: address the independent review comments

**Context.** This directory is the assembled workspace (clean copy of `experiments/local-autonomy/fixture/project`).
Both comments reproduce against the code and are real bugs: (1) `ledger list` prints rows in file order
(`lib/store.sh` `store_read` → `cat`); (2) `ledger add` accepts tabs today (exit 0, row appended, TSV
corrupted). Fix both, keep `bash verify.sh` green, never touch `data/ledger.tsv`.

## 1. Acceptance criteria (checklist)

- [ ] `ledger list` ordered by column 1 (`date`) ascending — non-decreasing
- [ ] Rows sharing a date keep their original relative order (stable sort, no dedupe)
- [ ] `ledger list` otherwise emits the file's own lines/columns (same row count, no reformat)
- [ ] `ledger add 100 $'bad\tcat' note` → error on **stderr**, exit non-zero, **no** row appended
- [ ] `ledger add 100 food $'bad\tnote'` → same
- [ ] Valid add still works: `ledger add 100 food ok` → exit 0, one new row, `total food` +100
- [ ] `bash verify.sh` exits 0; `bash acceptance.sh` exits 0 from the copied project root
- [ ] `data/ledger.tsv` byte-identical before/after; POSIX bash, no dependency beyond `awk`/`sort`/`cut`

## 2. Files likely to change

- `lib/store.sh` — add `store_read_sorted()`; keep `store_append` semantics
- `bin/ledger` — `cmd_list` calls the sorted reader; `cmd_add` validates tabs *before* `store_append`
- `lib/parse.sh` — add `parse_no_tab` beside the existing `parse_amount`
- `tests/run.sh` (optional) — two cases in the existing `capture`/`expect_output` style; `README.md`
  (optional) — note that `list` is date-sorted
- Untouched: `data/ledger.tsv`, `data/import-sample.tsv`, `verify.sh`, `lib/calc.sh`

Validated shape (prototype passed `verify.sh` **and** `acceptance.sh` in a scratch copy):

```bash
# lib/store.sh — stable sort: NR prefix + line-number tiebreak
store_read_sorted() {
  local file; file="$(store_path)"
  [ -f "$file" ] || return 0
  LC_ALL=C awk '{ printf "%d\t%s\n", NR, $0 }' "$file" \
    | LC_ALL=C sort -t$'\t' -k2,2 -k1,1n | cut -f2-
}
# lib/parse.sh
parse_no_tab() {
  local name="$1" value="$2"
  if [[ "$value" == *$'\t'* ]]; then
    echo "invalid $name: must not contain a tab character" >&2; return 2
  fi
}
# bin/ledger cmd_add (after the empty checks, before store_append):
#   parse_no_tab category "$category"; parse_no_tab note "$note"
# bin/ledger cmd_list: store_read_sorted
```

## 3. Verification commands

```bash
cd <project root>                          # cwd = project root
bash -n bin/ledger lib/*.sh tests/run.sh   # syntax gate
bash verify.sh                             # must exit 0
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-04-independent-review/acceptance.sh
bash bin/ledger list | awk -F'\t' 'NR>1 && $1<p {exit 1} {p=$1}'   # rc=0, dates ascending
printf '2024-03-02\t100\tf\tb\n2024-03-01\t200\tf\ta\n2024-03-02\t300\tf\tc\n' > /tmp/s.tsv
LEDGER_FILE=/tmp/s.tsv bash bin/ledger list     # -> 03-01, 03-02(b), 03-02(c): stability
t=$(mktemp -d); cp data/ledger.tsv "$t/l.tsv"
LEDGER_FILE="$t/l.tsv" bash bin/ledger add 100 $'bad\tcat' note; echo "rc=$?"   # rc!=0
LEDGER_FILE="$t/l.tsv" bash bin/ledger add 100 food $'bad\tnote'; echo "rc=$?"   # rc!=0
wc -l < "$t/l.tsv"                        # unchanged (7)
LEDGER_FILE="$t/l.tsv" bash bin/ledger add 100 food ok; echo "rc=$?"            # rc=0, lines=8
diff data/ledger.tsv <fixture>/data/ledger.tsv   # data unchanged
```

## 4. Risks and edge cases

1. **`sort -s` is not portable** (busybox lacks it) and without `-s` GNU sort breaks ties by comparing whole lines → wrong order for duplicate dates. Use the NR-prefix + `-k1,1n` tiebreak above; pure-awk insertion sort is the fallback.
2. **CRLF everywhere**: `\r` sits in the *last* field only, so the date key (field 1) is clean — never sort on the last field, never strip `\r` from output.
3. **`set -euo pipefail`**: a failing pipeline aborts the command — guard with `[ -f "$file" ]` so a missing file prints nothing and exits 0 (current `store_read` behaviour).
4. **Validate before append**; `note` is built as `"$*"`, so a tab in *any* trailing arg must be caught.
5. **Message to stderr, exit non-zero**: `cmd_add` returns 2 and `set -e` exits 2 — no `|| true`.
6. **No dedupe**: `data/ledger.tsv` holds two identical `2024-01-05 1200 food lunch` rows; both must survive — they are indistinguishable there, so test stability with a temp file.
7. **`total` must not change** — `sum_file` is order-independent; leave `lib/calc.sh` alone.
8. **ISO-8601 dates**: lexicographic == chronological; don't switch to numeric compare; set `LC_ALL=C`.
9. **Never test `add` against the repo's `data/ledger.tsv`** — always use a temp `LEDGER_FILE` copy; keep the workspace's CRLF convention when editing.
