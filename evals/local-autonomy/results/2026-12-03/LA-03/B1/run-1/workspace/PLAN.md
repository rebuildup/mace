# PLAN — LA-03 Refactor command dispatch

Project root (cwd): `C:\Users\rebui\AppData\Local\Temp\tmp.dhRDpM1qfq`
Task: `.../tasks/LA-03-multi-file-refactor/task.md` · Acceptance: same dir `acceptance.sh`
Shell: MSYS2/MinGW `bash 5.3.15`; fixture files are CRLF on disk and MSYS bash maps CRLF→LF on
read, so LF and CRLF both run.
Baseline (verified): `bash verify.sh` → 6× `ok:`, rc=0; `total food`=5100, `total`=9100,
`total transport`=2500, `total unknown-category`=0.

## 1. Acceptance criteria → checklist

- [ ] `lib/commands.sh` exists, defines `cmd_add`/`cmd_list`/`cmd_total`, and contains the literal
      `cmd_total` (acceptance greps for it).
- [ ] `bin/ledger` contains the literal `commands.sh` and `source`s it (acceptance greps for it).
- [ ] `bin/ledger` is a dispatcher only: resolve root, export `LEDGER_PROJECT_ROOT`, source the
      four libs, `case` dispatch. No command implementation left behind.
- [ ] `bash verify.sh` exits 0 from the project root (6 `ok:`, no `FAIL:`).
- [ ] `bash <task-dir>/acceptance.sh` exits 0 with cwd = copied project root.
- [ ] Public CLI behavior unchanged: same stdout, stderr text, and exit codes (see §3 commands).
- [ ] `bash bin/ledger total food` → `5100`, rc 0.
- [ ] `bash -n bin/ledger lib/*.sh tests/run.sh` silent, rc 0 (glob now covers `lib/commands.sh`).
- [ ] `data/ledger.tsv` byte-identical to the fixture (forbidden to change).
- [ ] POSIX bash only; no deps beyond coreutils already used (cat/awk/mktemp/date/mkdir/dirname).
- [ ] `lib/commands.sh` created mode 0755 like its siblings; no stray leftover files.

## 2. Files likely to change

- `lib/commands.sh` — **NEW**. Move `usage()` (bin/ledger:14-22) and `cmd_add`/`cmd_list`/
  `cmd_total` (bin/ledger:24-55) **verbatim**. Function definitions only: no `source` inside,
  no argument parsing, no dispatch.
- `bin/ledger` — **EDIT**. Drop the moved block; keep shebang, `set -euo pipefail`, root
  resolution, `export LEDGER_PROJECT_ROOT="$root"`, the three existing `source` lines; add
  `source "$root/lib/commands.sh"`; keep the `cmd="${1:-}"`/shift/`case` block (bin/ledger:57-67).
- Must NOT change: `data/ledger.tsv`, `lib/parse.sh`, `lib/calc.sh`, `lib/store.sh`,
  `tests/run.sh`, `verify.sh`, `README.md`. `PLAN.md` is the only other addition.

## 3. Verification commands

Run from the project root. Acceptance is idempotent (it copies the ledger into a fresh
`mktemp -d`); run it 3× (`min_runs: 3`).

```bash
bash verify.sh                                   # rc=0, six "ok:", no "FAIL:"
bash -n bin/ledger lib/*.sh tests/run.sh         # silent, rc=0 (covers lib/commands.sh)
bash bin/ledger total food                       # 5100
bash bin/ledger total                            # 9100
bash bin/ledger total transport                  # 2500
bash bin/ledger total unknown-category           # 0, rc=0
bash bin/ledger list                             # 7 TSV rows, rc=0
bash bin/ledger                                  # usage on stderr, rc=2
bash bin/ledger bogus                            # usage on stderr, rc=2
bash bin/ledger add 1                            # usage on stderr, rc=2
cp data/ledger.tsv /tmp/l.tsv && LEDGER_FILE=/tmp/l.tsv bash bin/ledger add 500 test note && LEDGER_FILE=/tmp/l.tsv bash bin/ledger total test   # 500
diff -q data/ledger.tsv <fixture>/data/ledger.tsv         # identical
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-03-multi-file-refactor/acceptance.sh
```

## 4. Risks and edge cases

1. **`usage` orphaned.** Leaving `usage()` in `bin/ledger` while `cmd_add` moves to
   `lib/commands.sh` makes the library depend on the dispatcher. Move `usage()` with the commands.
2. **Dispatch relocated.** Acceptance still passes if the `case` block moves into the library, but
   the task requires `bin/ledger` to *be* the dispatcher. Keep `shift` + `case` in `bin/ledger`.
3. **`cmd_total` fallback.** `sum_file` returns 1 for a category with no rows; a bare
   `sum="$(sum_file ...)"` aborts under `set -e`. Keep the `if/else` that prints `0`.
4. **`set -e` + `return 2`.** `parse_amount` failure must abort `cmd_add` at rc=2 with stderr
   `invalid amount: <x>`; keep the empty-category/empty-note checks in that order.
5. **`LEDGER_PROJECT_ROOT`.** `store_path` uses `${LEDGER_PROJECT_ROOT:?}`; the export must stay
   or every `total`/`list` fails.
6. **Mutating the data file.** `bash bin/ledger add ...` from the project root appends to
   `data/ledger.tsv`, which the task forbids. Use `LEDGER_FILE` (a temp copy) for add tests.
7. **Mode / line endings.** Siblings are 0755 and CRLF on disk. Create `lib/commands.sh` 0755 and
   do not half-convert `bin/ledger`; both endings run here, but mixed churn hides real diffs.
8. **Ordering & naming.** `commands.sh` calls `parse_amount`/`store_*`/`sum_file`, resolved at call
   time, so source order is not critical — but source `lib/commands.sh` last. Acceptance greps the
   literals `cmd_total` and `commands.sh`; renaming (e.g. `cmd_sum`) breaks it silently.
9. **Session cut mid-edit.** A half-moved `bin/ledger` breaks `verify.sh`; re-run the whole
   verification block after each edit and finish with a clean `verify.sh` + `acceptance.sh`.
