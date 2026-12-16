# PLAN — LA-01: add `ledger report <category>`

**Context.** The current directory *is* the assembled workspace (byte-identical copy of
`experiments/local-autonomy/fixture/project`); edit the copy only, never the frozen fixture.
`acceptance.sh` runs with cwd = project root; baseline `verify.sh` passes, `report` unimplemented.

## 1. Acceptance criteria (checklist)

- [ ] `ledger report food` → one line `food<TAB>5100<TAB>5`, exit 0
- [ ] `ledger report transport` → one line `transport<TAB>2500<TAB>1`, exit 0
- [ ] `ledger report unknown-category` → one line `unknown-category<TAB>0<TAB>0`, exit 0
- [ ] 3 TAB-separated fields, one trailing newline, no extra stdout/stderr; exit 0 for known
      *and* unknown categories (no usage text on stdout)
- [ ] `bash verify.sh` still exits 0; `bash acceptance.sh` exits 0 from the project root
- [ ] `add`/`list`/`total` unchanged: total=9100, total food=5100, total transport=2500,
      total unknown-category=0, list shows 7 rows
- [ ] `data/ledger.tsv` byte-identical afterwards; POSIX bash, no new external dependency

## 2. Files likely to change

- `bin/ledger` (primary): add `cmd_report()` + a `report)` dispatch case + `report <category>` in
  `usage()`. `cmd_report`: reject `$# -ne 1` (usage, return 2); `file="$(store_path)"`;
  `out="$(report_file "$file" "$category")"`; `printf '%s\t%s\n' "$category" "$out"` — category
  echoed verbatim, exactly one tab-separated line.
- `lib/calc.sh`: add ONE new function; do **not** modify `sum_file` (shared with `total`).
- `tests/run.sh` (optional): one `report` case in the existing `expect_output` style.
- `README.md` (optional): mention `report`. Untouched: `data/ledger.tsv`, `verify.sh`, `lib/parse.sh`, `lib/store.sh`.

Validated shape (prototype passed `acceptance.sh` in a scratch copy):

```bash
# lib/calc.sh — pure addition; sum_file must stay untouched
report_file() {              # <file> <category> -> "<sum>\t<count>"
  local file="$1" category="${2:-}" d a c n sum=0 count=0
  if [ -f "$file" ]; then
    while IFS=$'\t' read -r d a c n; do
      [ -n "${a:-}" ] || continue
      [ "$c" = "$category" ] || continue
      sum=$((sum + a)); count=$((count + 1))
    done < "$file"
  fi
  printf '%s\t%s\n' "$sum" "$count"
}
```

## 3. Verification commands

```bash
cd <workspace root>                        # cwd = project root
bash -n bin/ledger lib/*.sh tests/run.sh   # syntax gate (also inside verify.sh)
bash verify.sh                             # must exit 0
bash bin/ledger report food | cat -A       # -> food^I5100^I5$
bash bin/ledger report transport | cat -A  # -> transport^I2500^I1$
bash bin/ledger report unknown-category | cat -A   # -> unknown-category^I0^I0$
bash bin/ledger report food >/dev/null; echo "rc=$?"   # rc=0
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-01-new-feature/acceptance.sh
# regression: total | total food | total transport | total unknown-category | list
# data untouched: diff data/ledger.tsv <fixture>/data/ledger.tsv
```

## 4. Risks and edge cases

1. **`set -e` abort (top risk).** `sum_file` returns 1 on no match, so `sum="$(sum_file ...)"`
   kills the script → `report unknown-category` exits 1 and fails acceptance. Use the `if`-guard
   form (as `cmd_total` does) or the always-succeeds `report_file` above. (Verified.)
2. **Empty category.** `sum_file` treats `""` as *no filter* and sums everything (9100). With
   exact-match, `""` → `<TAB>0<TAB>0`. Recommended: `""` = no match (exit 0); *no argument* = usage error, exit 2.
3. **Row count ≠ unique entries.** Two identical `2024-01-05 1200 food lunch` rows exist — count 5, not 4. Never dedup.
4. **Data-file quirks.** Shipped `data/ledger.tsv` is CRLF: `\r` lands in the *last* field (note) only,
   so amount/category comparisons stay safe (prototype: 5100/5); a 3-field row would carry `\r` in
   the category and never match. Also `while read` drops a final line without `\n` (verified: 1200/1
   not 1900/2) — the shipped file ends `\r\n`; never rewrite it.
5. **Exact stdout / `set -u`.** Use `printf` with `\t`, no `echo -e`, no debug output, no extra blank
   line; echo the category back verbatim; use `${1:-}` and never touch `$1` unguarded.
6. **Don't dirty the data file.** Any `add` in a test must set `LEDGER_FILE` to a temp copy (as `tests/run.sh` does), else `data/ledger.tsv` is mutated and the constraint breaks.
7. **Regression surface.** `total` with no argument must still print 9100 and `total` for an unknown category must still print `0`; keep `sum_file` untouched.
8. **`LEDGER_FILE` override.** `cmd_report` should go through `store_path` so it works; a missing file should yield `<cat> 0 0`, exit 0 (mirror `store_read`'s `[ -f "$file" ]` guard).
