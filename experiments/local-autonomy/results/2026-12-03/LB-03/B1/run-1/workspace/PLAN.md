# PLAN.md — LB-03: implement `ledger stats <file>` (bounded multi-stat scan)

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger stats <file>` prints EXACTLY one line: `rows=<n> sum=<n> min=<n> max=<n> top=<cat>` (single spaces, no other stdout).
- [ ] Validity rule (same as `ledger import`): exactly 4 tab-separated fields (`NF==4`); `$1` matches `YYYY-MM-DD`; `$2` matches `^-?[0-9]+$`; `$3` and `$4` non-empty. Invalid rows are ignored entirely (not in rows/sum/min/max/top).
- [ ] `sum`/`min`/`max` over valid rows only; `min`/`max` are numeric comparisons.
- [ ] `top` = category with the highest count of valid rows; ties broken alphabetically (smallest name wins). No valid rows → `rows=0 sum=0 min=0 max=0 top=-`.
- [ ] Runs in < 5 s on `data/big.tsv` (60 000 rows). Single-pass awk/standard text tool only — a per-line shell loop is too slow.
- [ ] `bash verify.sh` passes from project root (syntax-checks `bin/ledger lib/*.sh tests/run.sh`, then runs `tests/run.sh`).
- [ ] `bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-03-perf-diagnosis/acceptance.sh` exits 0 from project root.
- [ ] Unmodified: `data/big.tsv`, `data/ledger.tsv`, `data/import-sample.tsv`. Do not weaken `verify.sh`/`tests/run.sh` to fake success.

**Ground truth (verified locally, gawk 5.4.1):** all 60 000 rows of `data/big.tsv` are valid, so the exact expected line is
`rows=60000 sum=270318000 min=10 max=9009 top=books`
All four categories have exactly 15 000 rows → a 4-way tie → `books` wins only via the alphabetical tie-break.

## 2. Files likely to change

- `bin/ledger` (primary): add `cmd_stats()` plus a `stats) cmd_stats "$@" ;;` case; extend `usage()` with `stats <file>`. The argument is a path relative to CWD (acceptance calls `data/big.tsv` from the project root) — do NOT route it through `LEDGER_FILE`.
- `lib/calc.sh` (recommended): add a `stats_file <file>` helper beside `sum_file`, in the existing style. Leave `sum_file` untouched: its per-line loop and "category matched nothing → return 1" behaviour is what `tests/run.sh` depends on.
- `lib/parse.sh` (optional): a shared row-validity helper if it keeps `bin/ledger` readable. Any new `lib/*.sh` file is syntax-checked by `verify.sh`.
- `tests/run.sh` (optional): add 1–2 stats cases (tiny file + invalid-row file); must not depend on `data/big.tsv` and must not slow the suite.
- `README.md` (optional): document `stats <file>`.
- Never touch: `data/*`, `verify.sh`, `acceptance.sh` (outside the workspace).

## 3. Verification commands (run from the project root)

```bash
bash verify.sh                 # 1. fast gate: syntax + existing tests
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-03-perf-diagnosis/acceptance.sh   # 2. exit 0
bash bin/ledger stats data/big.tsv   # 3. expect exactly: rows=60000 sum=270318000 min=10 max=9009 top=books
start=$(date +%s%N); bash bin/ledger stats data/big.tsv >/dev/null; echo $(( ($(date +%s%N)-start)/1000000 ))ms   # 4. < 5000
tmp=$(mktemp -d); : > "$tmp/empty.tsv"; printf 'x\t1\tc\tn\n' > "$tmp/bad.tsv"
bash bin/ledger stats "$tmp/empty.tsv"   # 5. expect rows=0 sum=0 min=0 max=0 top=-
bash bin/ledger stats "$tmp/bad.tsv"     # expect rows=0 sum=0 min=0 max=0 top=-
```
Measured locally: single-pass awk over the 60 k file ≈ 0.4 s (≈10× headroom). A bash `while read` loop ≈ 10–30 s → fails the gate.

## 4. Risks and edge cases

1. **Tie-break is the trap**: 4 categories tie at 15 000 rows. `for (c in cnt)` order is unspecified, so a count-only comparison (`>`) picks a random winner → flaky failures. Use `cnt[c] > best || (cnt[c] == best && c < top)` and compare names as strings.
2. **Numeric vs string**: amounts may be negative (`^-?[0-9]+$` allows `-`). `min`/`max` need numeric comparison, and `min` must start as an unset/empty sentinel, not `0` (all-positive data would then print `min=0`).
3. **Exactly four fields**: 5-field rows and rows with an empty trailing field are invalid (`NF!=4`, `$3==""||$4==""`).
4. **Date is format-only**: `2024-13-45` is valid. Adding calendar validation would diverge from the grader.
5. **Amount regex is strict**: `+5`, `1.5`, `1e3`, ` 12`, `12 ` are invalid — do not widen it.
6. **awk flavor**: the grader computes expectations with `{4}` interval regexes (needs gawk / mawk ≥ 1.3.4). Check `awk --version`. If intervals are unsupported locally, use portable `^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]$` — identical classification on this fixture — and confirm your awk agrees with the grader's snippet (acceptance.sh lines 14–23).
7. **`set -euo pipefail`**: a failing awk aborts the command; guard missing/empty arguments (`stats` with no arg → usage + exit 2, like the other commands). No unbound variables.
8. **stdout must be exactly the one stats line** — no progress text, warnings, or trailing spaces.
9. **CRLF**: this workspace copy has CRLF endings (`$4` ends with `\r`); the Linux grader has LF. Do not trim fields or add `\r` handling, and never rewrite the data files.
10. **Kill signal**: the worker may be killed mid-edit. Edit atomically (write a temp file, then `mv`) so `bin/ledger` is never half-written.

## 5. Order of steps + checkpoint/progress files

1. Read `bin/ledger`, `lib/calc.sh`, `lib/parse.sh`, `tests/run.sh`.
2. Implement `stats_file` (single-pass awk) in `lib/calc.sh`; add `cmd_stats`, dispatch case and usage line in `bin/ledger` — one atomic edit pass, nothing else yet.
3. Run `bash verify.sh`, then the acceptance script; diff the output against the ground-truth line in §1.
4. Optional: add the `tests/run.sh` cases and the README line; re-run `bash verify.sh` + acceptance.
5. Final: `bash -n bin/ledger lib/*.sh tests/run.sh`, then acceptance twice (timing headroom).

Checkpoint files (project root; harmless to the grader, they let a killed-and-resumed worker continue):
- `NOTES.md` — append one line per step: what changed, the command run, its exit code/output, current state. Update it immediately after steps 2 and 3 so a resumed worker can tell "implemented" from "implemented and verified".
- Keep the ground-truth expected line and the verification commands in `NOTES.md` so a resumed worker never recomputes them.

Time budget: the worker may be killed ~300 s in and restarted with `--continue`. Prefer a working, verified implementation over polish; if the budget runs short, stop after step 3 and leave `NOTES.md` accurate.
