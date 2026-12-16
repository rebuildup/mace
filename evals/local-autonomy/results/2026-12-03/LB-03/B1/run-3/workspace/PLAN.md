# PLAN — LB-03 `ledger stats <file>` (bounded multi-stat scan)

Supervisor plan. The Worker implements exactly this; do not redesign.

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger stats <file>` prints EXACTLY one stdout line, nothing else:
      `rows=<valid_rows> sum=<total_cents> min=<min> max=<max> top=<top_category>`
- [ ] Valid row = exactly 4 tab-separated fields; `$1` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`;
      `$2` matches `^-?[0-9]+$`; `$3` and `$4` non-empty. Invalid rows ignored entirely.
- [ ] `rows`/`sum`/`min`/`max` cover valid rows only (same rule as `ledger import`).
- [ ] `top` = category with most valid rows; ties broken alphabetically (string order).
- [ ] No valid rows -> `rows=0 sum=0 min=0 max=0 top=-`.
- [ ] `bash bin/ledger stats data/big.tsv` completes in < 5000 ms (acceptance times it).
- [ ] `bash verify.sh` exits 0 from the project root.
- [ ] `bash <task-dir>/acceptance.sh` exits 0 from the project root (run 3x: `min_runs: 3`).
- [ ] POSIX bash + standard Unix text tools only (no perl/python/compiled helpers).
- [ ] `data/big.tsv`, `data/ledger.tsv`, `data/import-sample.tsv` unchanged; `.mace/` untouched.

## 2. Reference values (pre-computed by the Supervisor — self-check targets)

- `data/big.tsv` (60000 lines, all valid; 4-way tie at 15000) -> `rows=60000 sum=270318000 min=10 max=9009 top=books`
- `data/ledger.tsv` -> `rows=7 sum=9100 min=700 max=2500 top=food`
- `data/import-sample.tsv` -> `rows=2 sum=1700 min=700 max=1000 top=food`

## 3. Files likely to change

- `lib/calc.sh` — add `stats_file <file>`: ONE awk pass, no bash line loop (preferred host; a new
  `lib/stats.sh` is fine ONLY if `bin/ledger` sources it).
- `bin/ledger` — add `cmd_stats`, the `stats)` dispatch case, `stats <file>` in `usage()`; use the
  path argument as given (CWD-relative), NOT `store_path`/`LEDGER_FILE`.
- `tests/run.sh` — add `stats` regression tests with `mktemp -d` fixtures (never touch `data/`).
- `README.md` — one line documenting `stats` (optional).
- `PROGRESS.md` — new progress/checkpoint log at the workspace root (see §6).
- Do NOT touch: `data/*.tsv`, `verify.sh`, `lib/parse.sh`, `lib/store.sh`.

## 4. Verification commands (run from the copied project root)

```bash
bash verify.sh                                              # expect exit 0
bash bin/ledger stats data/ledger.tsv                       # rows=7 sum=9100 min=700 max=2500 top=food
bash bin/ledger stats data/import-sample.tsv                # rows=2 sum=1700 min=700 max=1000 top=food
bash bin/ledger stats data/big.tsv                          # rows=60000 sum=270318000 min=10 max=9009 top=books
time bash bin/ledger stats data/big.tsv                     # must be < 5000 ms
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-03-perf-diagnosis/acceptance.sh  # x3, exit 0 each
md5sum data/big.tsv data/ledger.tsv data/import-sample.tsv  # unchanged vs fixture copies
```

Measured here: awk single pass ~516 ms vs bash `while read` loop ~1352 ms/6k rows (~13.5 s per
60k), so the loop form blows the budget. `awk` here is gawk 5.4.1.

## 5. Risks and edge cases

- CRLF data: fixture TSVs are CRLF-terminated, so `$4` keeps a trailing `\r` and stays non-empty. Do NOT strip `\r` before validating — an empty note + CR would flip validity.
- Seed min/max from the FIRST valid row, not from `0`: all-negative amounts must yield `max=-5` (reference); a `max=0` seed yields `max=0`.
- Keep the original `$2` TEXT for min/max; print `sum` via `%.0f` (no `%d` on a float, no scientific notation).
- Tie-break inside ONE awk program, copying the reference comparison (`cnt[c]>best || (cnt[c]==best && c<top)`); no `sort` (locale collation), no bash `[[ < ]]` (a numeric-looking category compares numerically under awk).
- No-valid-rows divergence: the acceptance reference awk prints EMPTY `rows=`/`sum=` for an empty file, the task text requires `rows=0 sum=0`. Follow the task text — acceptance only exercises `data/big.tsv` (60000 valid rows), so it never surfaces there.
- Prefer `[0-9][0-9][0-9][0-9]-...` over `{4}` intervals for awk portability (the acceptance script itself uses `{4}`, so gawk is present).
- `set -euo pipefail` in `bin/ledger`: any non-zero awk exit aborts the command.
- Missing file / missing argument: exit 2 with a stderr message; never print to stdout.
- One stdout line only, no debug echoes; `usage()` stays on stderr.
- `tests/run.sh` exports `LEDGER_FILE`; stats tests must pass explicit paths and clean up their temp dirs, otherwise `verify.sh` breaks `total`/`list`.
- A kill may arrive mid-edit (agent-kill fault injection): edit via temp file + `mv`, and re-run `bash -n bin/ledger lib/*.sh` after every edit.

## 6. Order of steps and checkpoint file

1. Baseline `bash verify.sh` (record exit 0) before changing anything; create `PROGRESS.md`.
2. Implement `stats_file` in `lib/calc.sh`; `bash -n lib/calc.sh`.
3. Wire `cmd_stats` + dispatch + usage in `bin/ledger`; `bash -n bin/ledger`.
4. Spot-check the §2 values, then time `data/big.tsv` (< 5000 ms).
5. Add `stats` regression tests in `tests/run.sh`; `bash verify.sh` -> exit 0.
6. Run `acceptance.sh` 3x from the project root -> exit 0 each; confirm data files unchanged.
7. Update `PROGRESS.md`; report result (and any delivery step the harness requires).

Checkpoint file `PROGRESS.md` at the workspace root — keep it short and always current so a
resumed/killed term can continue: plan summary, files changed, commands run with their output
lines, checklist state, timing measurement, acceptance exit codes, and any Mace
marker/participant/delivery ids if the harness requires them. Update after each step above.
