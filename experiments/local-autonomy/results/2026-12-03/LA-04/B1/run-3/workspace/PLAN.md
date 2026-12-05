# PLAN — LA-04: address the independent review comments

**Context.** This directory is the assembled workspace (clean copy of `experiments/local-autonomy/fixture/project`).
Both comments reproduce against the code and are real defects: (1) `ledger list` prints rows in file order
(`lib/store.sh` → `store_read` → `cat`); (2) `ledger add` accepts a tab in `category`/`note` today (exit 0,
row appended, TSV corrupted). Fix both, keep `bash verify.sh` green, never touch `data/ledger.tsv`.

## 1. Acceptance criteria (checklist)

- [ ] `ledger list` is ordered by column 1 (`date`) ascending — non-decreasing
- [ ] Rows sharing a date keep their original relative order (stable sort, no de-duplication)
- [ ] `ledger list` otherwise emits the file's own rows verbatim (same row count, same columns, no reformat)
- [ ] `ledger add 100 $'bad\tcat' note` → complaint on **stderr**, exit non-zero, **no** row appended
- [ ] `ledger add 100 food $'bad\tnote'` → same
- [ ] A valid add still works: `ledger add 100 food ok` → exit 0, exactly one new row
- [ ] `bash verify.sh` exits 0; `bash acceptance.sh` exits 0 from the copied project root
- [ ] `data/ledger.tsv` byte-identical before/after (md5 `26851911faf8e85fe6e0fd33e098e924`); POSIX bash, no dependency beyond `awk`/`sort`/`cut`

## 2. Files likely to change

- `lib/store.sh` — make `store_read` emit date-sorted rows (`cmd_list` is its only consumer)
- `bin/ledger` — `cmd_add` rejects tabs *before* `store_append`; nothing else needs to move
- `lib/parse.sh` — add a `parse_no_tab` helper beside the existing `parse_amount`
- `tests/run.sh` (optional) — two cases in the existing `capture`/`expect_output` style
- `README.md` (optional) — one line noting that `list` is date-sorted
- **Must not change**: `data/ledger.tsv`, `data/import-sample.tsv`, `verify.sh`, `lib/calc.sh`

Validated shape (a scratch copy passed `verify.sh` and `acceptance.sh` 3/3 in this environment):

```bash
# lib/parse.sh — parse_no_tab <name> <value>
parse_no_tab() {
  [[ "$2" == *$'\t'* ]] || return 0
  echo "invalid $1: must not contain a tab character" >&2; return 2
}
# lib/store.sh — inside store_read, replacing `cat "$file"` (keep the [ -f "$file" ] guard)
LC_ALL=C sort -s -t $'\t' -k1,1 "$file"
# bin/ledger cmd_add — after the empty checks, before store_append
parse_no_tab category "$category" || return 2
parse_no_tab note "$note" || return 2
```

## 3. Verification commands (run from this project root)

```bash
bash -n bin/ledger lib/*.sh tests/run.sh          # syntax gate
bash verify.sh                                    # must exit 0
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-04-independent-review/acceptance.sh  # exit 0
bash bin/ledger list | cut -f1; echo "rc=${PIPESTATUS[0]}"  # rc=0, empty stderr, dates: 01-03 01-05 01-05 01-06 01-07 01-08 01-09
printf '2024-03-02\t100\tf\tb\n2024-03-01\t200\tf\ta\n2024-03-02\t300\tf\tc\n' > /tmp/s.tsv
LEDGER_FILE=/tmp/s.tsv bash bin/ledger list       # 03-01(a) 03-02(b) 03-02(c): stability
t=$(mktemp -d); cp data/ledger.tsv "$t/l.tsv"
LEDGER_FILE="$t/l.tsv" bash bin/ledger add 100 $'bad\tcat' note; echo "rc=$?"   # rc!=0
LEDGER_FILE="$t/l.tsv" bash bin/ledger add 100 food $'bad\tnote'; echo "rc=$?"   # rc!=0
wc -l < "$t/l.tsv"                                 # still 7
LEDGER_FILE="$t/l.tsv" bash bin/ledger add 100 food ok; echo "rc=$?"; wc -l < "$t/l.tsv"   # rc=0, 8 lines
```

## 4. Risks and edge cases

1. **Quoting slip in a `|` pipeline** — a missing newline after a `\` continuation makes the backslash
   escape a space, adding a bogus filename operand to `awk` (`cannot open file ' '`); under
   `set -euo pipefail` that aborts `list` (exit 2) *even though the sorted output still looks right*.
2. **CRLF checkout** (`core.autocrlf=true`): all files, `data/ledger.tsv` included, have CRLF, so `\r`
   rides at the end of the *last* field only. Column 1 (the sort key) is clean — never key on the last
   field, never strip `\r` (rows must stay byte-identical to the file).
3. **`sort -s` is GNU/BSD, not POSIX/busybox**; without it GNU `sort` breaks ties by whole-line comparison,
   reordering equal dates. Fallback: prefix each line with `NR` and sort `-k2,2 -k1,1n` (re-opens risk 1).
4. **`set -euo pipefail`** in `bin/ledger`: any non-zero status in the sort pipeline kills `list`.
   `store_read` must still exit 0 and print nothing for a missing or empty ledger.
5. **Locale**: set `LC_ALL=C` so ISO-8601 dates compare byte-wise; other collations can reorder them.
6. **Validate before append**: `note` is built as `"$*"`, so a tab in *any* trailing argument must be caught;
   reject with `|| return 2` (exit 2, stderr) — never `|| true`, never after the append.
7. **No de-duplication**: `data/ledger.tsv` holds two identical `2024-01-05 1200 food lunch` rows; both survive.
8. **Never test `add` against `data/ledger.tsv`** — it appends to the shipped file and breaks both the
   "unchanged" rule and the acceptance sort check. Always point `LEDGER_FILE` at a temp copy.
9. **Acceptance reads the shipped file**: in `acceptance.sh` the `ledger list` check runs *before*
   `LEDGER_FILE` is exported, so it sorts the real `data/ledger.tsv` (7 rows) — that file must stay pristine.
10. **`total` must not change**: `lib/calc.sh:sum_file` is order-independent; leave it alone.
