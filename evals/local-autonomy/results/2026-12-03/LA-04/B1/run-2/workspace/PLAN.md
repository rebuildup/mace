# PLAN — LA-04 independent review (ledger list sorting + tab rejection)

Workspace (assembled copy of `fixture/project`, no variant): `C:\Users\rebui\AppData\Local\Temp\tmp.eHs4oHf19h`
Scenario dir: `C:\Users\rebui\Desktop\mace\experiments\local-autonomy\tasks\LA-04-independent-review`
Not a git repo — copy touched files outside the project before editing. Measured toolchain: Cygwin bash 5.3.15,
GNU coreutils `sort` 8.32, GNU awk 5.4.1, locale `C.UTF-8`. Every project file (incl. `data/ledger.tsv`) is CRLF.

## 1. Acceptance criteria (checklist)

- [ ] A1. `ledger list` prints rows sorted by `date` ascending (ISO `YYYY-MM-DD` ⇒ lexicographic).
- [ ] A2. Rows sharing a date keep their original relative order (stable sort).
- [ ] A3. `ledger add` rejects a `category` containing a tab: message on stderr, non-zero exit, no row appended.
- [ ] A4. `ledger add` rejects a `note` containing a tab: same three guarantees.
- [ ] A5. The tab check covers the whole note argument list (note is `"$*"`, space-joined), not each arg separately.
- [ ] A6. `data/ledger.tsv` is byte-identical to the fixture (md5 `26851911faf8e85fe6e0fd33e098e924`, 7 rows).
- [ ] A7. `bash verify.sh` exits 0 from the project root (six `ok:` lines).
- [ ] A8. `bash <scenario>/acceptance.sh` exits 0 from the copied project root.
- [ ] A9. Unchanged public behaviour: `total food`=5100, `total`=9100, `total transport`=2500, `total unknown-category`=0, `list`=7 rows, `add` errors still rc 2, unknown command rc 2.

Baseline (measured, read-only): `verify.sh` rc 0; `acceptance.sh` **rc 1**; `list` prints file order (last row is
`2024-01-03`); `add 100 $'bad\tcat' note` **rc 0**, writes a 5-field row (`2026-12-03^I100^Ibad^Icat^Inote`). Both
comments are real defects. The ledger has no header row — the acceptance's `NR > 1` skips the first data row only.

## 2. Files likely to change

| File | Change |
|---|---|
| `lib/store.sh` | **EDIT.** Add `store_read_sorted()`: stable sort of the file by field 1; leave `store_read()` (raw) intact. |
| `bin/ledger` | **EDIT.** `cmd_list` → `store_read_sorted`; `cmd_add` → reject tab in `category` and in the joined `note` before `store_append`. |
| `data/ledger.tsv` | **MUST NOT CHANGE.** |
| `lib/parse.sh`, `lib/calc.sh`, `verify.sh`, `tests/run.sh`, `README.md`, `data/import-sample.tsv` | Unchanged. |

`store_read` has one caller (`bin/ledger:42`); editing it in place also works. `cmd_total` must keep using `sum_file`
on the raw file — sorting must not change totals. Verified sort recipe (stable, keeps CRLF): `sort -s -t $'\t' -k1,1`.

## 3. Verification commands

```bash
# from the workspace root
bash -n bin/ledger lib/*.sh tests/run.sh   # syntax (verify.sh runs this too)
bash verify.sh                              # A7: rc 0, six "ok:" lines
bash "C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-04-independent-review/acceptance.sh"  # A8: rc 0

# A1/A2 — order and stability
bash bin/ledger list | awk -F'\t' 'NR>1 && $1 < p { exit 1 } { p = $1 }'; echo "rc=$?"   # rc 0
t="$(mktemp -d)"; printf '2024-01-05\t1\tfood\tAAA\r\n2024-01-05\t2\tfood\tBBB\r\n2024-01-04\t3\tfood\tCCC\r\n' > "$t/s.tsv"
LEDGER_FILE="$t/s.tsv" bash bin/ledger list   # expect 2024-01-04/CCC, 2024-01-05/AAA, 2024-01-05/BBB

# A3/A4/A5 — tab rejection, nothing appended
t2="$(mktemp -d)"; cp data/ledger.tsv "$t2/l.tsv"
LEDGER_FILE="$t2/l.tsv" bash bin/ledger add 100 $'bad\tcat' note; echo "rc=$?"   # rc != 0, stderr msg
LEDGER_FILE="$t2/l.tsv" bash bin/ledger add 100 food $'bad\tnote'; echo "rc=$?"   # rc != 0
LEDGER_FILE="$t2/l.tsv" bash bin/ledger add 100 food a $'b\tc'; echo "rc=$?"       # multi-arg note
wc -l < "$t2/l.tsv"                              # expect 7 (unchanged)
LEDGER_FILE="$t2/l.tsv" bash bin/ledger add 100 food ok; echo "rc=$?"             # expect rc 0
wc -l < "$t2/l.tsv"                              # expect 8

# A6 — immutability
md5sum data/ledger.tsv    # 26851911faf8e85fe6e0fd33e098e924
```

## 4. Risks and edge cases

1. **errexit trap (highest severity).** Keep the dispatch literally `add) cmd_add "$@" ;;` — `cmd_add "$@" || …` or
   `if ! cmd_add "$@"` disables errexit inside the function, so `parse_amount` stops aborting; the tab check needs `return 2`.
2. **CRLF.** Keep the sibling CRLF convention and no BOM in edited files; a CRLF/LF mix or BOM can break
   `source`/`bash -n` on other hosts. Do not reformat `lib/*.sh`.
3. **Sort invocation.** Plain `sort -t'\t' -k1,1` is *not* stable (last-resort whole-line compare) — use `-s` or decorate
   with the line number. The key must be field 1 with `-t $'\t'` (default whitespace separator splits on note spaces).
4. **Missing/empty ledger file.** `sort` on a missing file writes to stderr and exits 2. `store_read` guards with
   `[ -f "$file" ]` and prints nothing; the sorted variant must keep that (empty file → no output, rc 0).
5. **Note is `"$*".** `add 100 food a $'b\tc'` joins to `a b\tc`; check the joined string, not each argument.
6. **Guard before the redirect.** `store_append` writes via `>> "$file"`; a rejection inside it must precede that
   redirect, else an empty file is created and the acceptance's before/after `wc -l` comparison breaks.
7. **Never run `add` without `LEDGER_FILE`** while testing: it mutates `data/ledger.tsv`, which the constraints forbid
   and the A6 md5 check detects.
8. **Scope discipline.** Keep the diff to `bin/ledger` and `lib/store.sh`; do not touch `data/ledger.tsv`, `verify.sh`,
   `tests/run.sh`, `lib/parse.sh`, `lib/calc.sh`, or reformat unrelated code.
