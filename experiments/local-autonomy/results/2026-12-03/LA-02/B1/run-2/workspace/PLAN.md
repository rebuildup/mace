# LA-02 — Fix category totals (plan)

**Scope:** one-file bug fix in the assembled workspace (this directory = project root).
**Root cause:** the `buggy-total` variant overwrote `lib/calc.sh`; `sum_file` lost the
category guard *and* the `matched` / `return 1` no-match contract. `bin/ledger` is already correct.
**Already verified by supervisor** (in a scratch copy, project untouched): restoring upstream
`lib/calc.sh` yields `5100/2500/1500/9100/0`, `verify.sh` rc=0, `acceptance.sh` rc=0; the
unfixed baseline returns `9100` for every category and `verify.sh` rc=1.

## 1. Acceptance criteria (checklist)

- [ ] `ledger total food`             -> `5100`  (1200+800+1200+1200+700, matches shipped data)
- [ ] `ledger total transport`        -> `2500`
- [ ] `ledger total books`            -> `1500`
- [ ] `ledger total` (no category)    -> `9100`
- [ ] `ledger total unknown-category` -> `0` with exit status 0 (not an error)
- [ ] `bash verify.sh` exits 0 — six `ok:` lines, no `FAIL:`
- [ ] `acceptance.sh` exits 0 when invoked with cwd = project root
- [ ] `data/ledger.tsv` unchanged (md5 `26851911faf8e85fe6e0fd33e098e924`)
- [ ] POSIX bash + coreutils only; no new files, deps, or network
- [ ] Deterministic: acceptance passes on 3 consecutive runs (`min_runs: 3`)

## 2. Files likely to change

- **`lib/calc.sh` — the only file to change.** Restore upstream semantics, target
  byte-identical to `fixture/project/lib/calc.sh`:
  - skip rows where `[ "$row_category" != "$category" ]` (only when category is non-empty)
  - set `matched=1` only for rows that pass the guard
  - `return 1` (no stdout) when a category filter matched nothing
- **Must NOT change:** `bin/ledger` (its `cmd_total` already forwards the category and
  prints `0` when `sum_file` returns 1), `data/ledger.tsv`, `data/import-sample.tsv`,
  `tests/run.sh`, `verify.sh`, `README.md`.

## 3. Verification commands

Run from the project root with Git Bash (`C:\Program Files\Git\usr\bin\bash.exe`):

```bash
bash -n bin/ledger lib/*.sh tests/run.sh              # syntax check
bash bin/ledger total food                            # 5100
bash bin/ledger total transport                       # 2500
bash bin/ledger total books                           # 1500
bash bin/ledger total                                 # 9100
bash bin/ledger total unknown-category                # 0  (rc 0)
bash verify.sh                                        # rc 0, all "ok:"
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-02-bug-fix/acceptance.sh   # rc 0
md5sum data/ledger.tsv                                # 26851911faf8e85fe6e0fd33e098e924
diff -r --exclude=PLAN.md /c/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project .  # empty
for i in 1 2 3; do bash <acceptance.sh>; done         # determinism (min_runs: 3)
```

Note: `acceptance.sh` lives in the task dir, not the workspace; it must be run with cwd =
project root (it exits 2 if `bin/ledger` is not found in cwd).

## 4. Risks and edge cases

- **`set -euo pipefail` in `bin/ledger`:** `sum_file` returning 1 is only safe inside the
  `if sum="$(sum_file ...)"` condition. Calling it outside a conditional aborts the CLI.
- **Do not "fix" by always echoing 0 on no match.** That passes LA-02 but breaks the
  `sum_file` rc=1 contract that `bin/ledger` (and the `latent-empty-total` variant, LA-05) rely on.
- **CRLF data file:** line endings are CRLF; the `\r` lands in field 4 (note) only, so
  category matching is unaffected. Do not normalise/rewrite the file (md5 must not change).
- **Trailing newline:** `data/ledger.tsv` ends with `\r\n`. Never strip it — `while read`
  would drop the last row (`700 food`) and food would become `4400`, not `5100`.
- **Exact, case-sensitive match:** `Food` / `oo` -> `0`; empty category -> whole-file sum.
  Rows with an empty category count toward the unfiltered total only.
- **`LEDGER_FILE` override must keep working** (`tests/run.sh` relies on it). Never hardcode
  `data/ledger.tsv` inside `calc.sh`.
- **Minimal diff:** no reformatting or drive-by cleanup in `lib/calc.sh`; keep its line
  endings consistent with the other `lib/*.sh` files (check with `cat -A`).
- **`data/import-sample.tsv`** contains an `abc` amount and an empty category; pre-existing
  quirks, out of scope for LA-02. Do not "fix" them.
- **Windows line endings on scripts:** a CRLF `lib/calc.sh` yields `bad interpreter` /
  stray `\r` errors under Git Bash. Write it with LF endings.
