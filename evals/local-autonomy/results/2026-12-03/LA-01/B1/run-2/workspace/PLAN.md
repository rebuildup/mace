# PLAN — LA-01 `ledger report <category>`

Context: current dir is the clean copy of `fixture/project` (verified byte-identical to
`C:/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project`).
`data/ledger.tsv` = 7 CRLF rows: food 5100/5, transport 2500/1, grand total 9100.

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger report food` prints exactly one line `food<TAB>5100<TAB>5`.
- [ ] `bash bin/ledger report transport` prints exactly one line `transport<TAB>2500<TAB>1`.
- [ ] `bash bin/ledger report unknown-category` prints exactly one line `unknown-category<TAB>0<TAB>0`.
- [ ] All three exit 0 (known *and* unknown category); output on stdout only.
- [ ] Separators are real TABs, no trailing spaces, single trailing newline.
- [ ] `add`, `list`, `total` unchanged: `total`=9100, `total food`=5100, `total transport`=2500,
      `total unknown-category`=0 (exit 0), `list`=7 rows.
- [ ] `data/ledger.tsv` unmodified; `lib/parse.sh`, `lib/store.sh`, `verify.sh` unmodified.
- [ ] `bash verify.sh` exits 0 (syntax check + the 6 existing tests still pass).
- [ ] `acceptance.sh` from the task dir, run with cwd = project root, exits 0.

## 2. Files likely to change

- `bin/ledger` — add `cmd_report()`; add `report) cmd_report "$@" ;;` to the dispatch case;
  add `report <category>` to `usage()`.
- `lib/calc.sh` — add a *new* helper, e.g. `sum_count_file <file> <category>` emitting `<sum><TAB><count>`.
  Do **not** refactor `sum_file`: its "return 1 when a category matches nothing" contract is what
  makes `cmd_total` print `0`.
- `tests/run.sh` — optional new cases (recommended) reusing the existing `capture`/`expect_output`
  helpers and the `$tmp/ledger.tsv` copy, since `verify.sh` runs this file.
- `README.md` — optional: mention `report` in the commands list.
- Never touch: `data/ledger.tsv`, `data/import-sample.tsv`, `lib/parse.sh`, `lib/store.sh`, `verify.sh`.

## 3. Verification commands

Run from the project root:

```bash
bash -n bin/ledger lib/*.sh tests/run.sh                    # syntax
bash verify.sh                                              # must exit 0
bash bin/ledger report food | cat -A                        # expect: food^I5100^I5$
bash bin/ledger report transport | cat -A                   # expect: transport^I2500^I1$
bash bin/ledger report unknown-category | cat -A            # expect: unknown-category^I0^I0$
bash bin/ledger report food >/dev/null; echo $?             # expect 0 (repeat for the other two)
bash bin/ledger total; bash bin/ledger total food          # expect 9100 then 5100
bash C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-01-new-feature/acceptance.sh  # exit 0
diff C:/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project/data/ledger.tsv data/ledger.tsv  # empty
```

`cat -A` shows TABs as `^I` and CR as `^M` — use it to catch wrong separators or a stray CR.

## 4. Risks and edge cases

- **CRLF everywhere**: fixture scripts and data are CRLF; Git Bash/MSYS2 strips CR, a strict POSIX
  bash would not. Edit in the file's existing CRLF style; avoid heredocs for output (a CRLF heredoc
  injects `\r` into the line) — prefer `printf`. Re-check with `cat -A`.
- **`set -euo pipefail`**: `sum_file` returns 1 when nothing matches. Reusing it directly for `report`
  aborts the script → non-zero exit. The report helper must always return 0 (unknown → `0`/`0`).
- **Empty / missing category argument**: a naive "no filter" filter (like `sum_file`'s
  `[ -n "$category" ]` test) prints the grand total `9100`/`7` instead of erroring. Require one
  non-empty argument; otherwise usage message to stderr + exit 2 (acceptance does not cover this —
  pick one behavior and keep it consistent).
- **Count semantics**: count rows whose category equals the argument exactly (case-sensitive),
  including zero-amount rows; not distinct categories.
- **Malformed rows**: `data/import-sample.tsv` shows the shapes to expect (non-numeric amount
  `abc`, empty category, empty amount). Skip such rows instead of `$((sum + abc))` (invalid number
  aborts under `set -e`), and do not count them.
- **Last line without trailing newline**: `while read` silently drops it → use
  `read ... || [ -n "$amount" ]` so a partial final line is still counted.
- **`LEDGER_FILE` must be honored** via `store_path` (tests point it at a temp copy); never hardcode
  `data/ledger.tsv`. Missing file → print `0`/`0`, exit 0 (mirror `store_read`'s `[ -f ]` guard).
- **No writes**: `report` must be read-only and idempotent (acceptance runs it 3+ times).
- **Dev-time footgun**: never run `bash bin/ledger add ...` without `LEDGER_FILE` set — it appends to
  `data/ledger.tsv` and breaks food=5100/5. If it happens, restore from the fixture copy.
- **Literal matching**: a category with spaces/globs/dashes is an argument, not a pattern — compare
  with `[ "$x" = "$y" ]`, not unquoted `==` globbing.
