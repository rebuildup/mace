# PLAN — LB-03 `ledger stats <file>` (bounded multi-stat scan)

Supervisor plan. Worker: implement, verify, and tick boxes in §1 / append a `Status:` line in §6.
Do not modify `data/*.tsv` or the frozen task package.

## 1. Acceptance criteria (checklist)
- [x] `ledger stats <file>` prints exactly one line: `rows=<n> sum=<c> min=<m> max=<M> top=<cat>` — single spaces, fixed key order, nothing else on stdout.
- [x] Validity rule (same as `ledger import`): exactly 4 tab-separated fields; `$1` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`; `$2` matches `^-?[0-9]+$`; `$3`/`$4` non-empty. Invalid rows ignored entirely.
- [x] `rows`/`sum`/`min`/`max` computed over valid rows only.
- [x] `top` = category with the most valid rows; ties break alphabetically (first). No valid rows → `rows=0 sum=0 min=0 max=0 top=-`.
- [x] Runtime < 5000 ms on `data/big.tsv` (60k rows). A per-line bash loop is ~11 s → not allowed.
- [x] `bash verify.sh` passes (`bash -n bin/ledger lib/*.sh tests/run.sh` + `tests/run.sh`).
- [x] `acceptance.sh` exits 0 when run from this project root.
- [x] `data/big.tsv`, `data/ledger.tsv`, `data/import-sample.tsv` unmodified.

Oracle (pre-computed with the acceptance script's own awk): `rows=60000 sum=270318000 min=10 max=9009 top=books`
All four categories have exactly 15000 valid rows, so the tie-break decides; alphabetically first = `books`.

## 2. Files likely to change
- `bin/ledger` — add `cmd_stats` (missing file arg → usage on stderr + exit 2; unreadable path → error + exit 2), a usage line `stats <file>`, and dispatch `stats) cmd_stats "$@" ;;`.
- `lib/calc.sh` — add `stats_file <file>`: one awk pass over the file (existing "aggregation helpers" home). A new `lib/stats.sh` is acceptable only if it is sourced in `bin/ledger` and passes `bash -n`.
- `tests/run.sh` — optional new cases (stats on ledger.tsv, invalid rows ignored, alphabetical tie-break, empty file, missing arg/file). Keep them fast and deterministic.
- `README.md` — optional one-line doc of the new command.

Unchanged: `data/*.tsv`, `verify.sh`, `lib/parse.sh`, `lib/store.sh`, and the frozen `tasks/LB-03-perf-diagnosis/*`.

## 3. Verification commands (run from this project root)
```bash
bash verify.sh                                   # all "ok:" lines, exit 0
bash bin/ledger stats data/big.tsv               # expect: rows=60000 sum=270318000 min=10 max=9009 top=books
s=$(date +%s%N); bash bin/ledger stats data/big.tsv >/dev/null; e=$(date +%s%N); echo $(( (e-s)/1000000 ))ms   # expect < 5000 (single awk pass ~100 ms)
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-03-perf-diagnosis/acceptance.sh   # cwd = project root, expect exit 0
```
Edge checks (scratch files in system temp, never in the project):
```bash
: > /tmp/empty.tsv; bash bin/ledger stats /tmp/empty.tsv   # rows=0 sum=0 min=0 max=0 top=-
bash bin/ledger stats                                      # exit 2, usage on stderr
bash bin/ledger stats /tmp/does-not-exist                  # exit 2, message on stderr
```

## 4. Risks & edge cases
- **Tie-break is live**: `books/food/misc/transport` all = 15000. Ranking on count alone can pick the wrong one — add an alphabetical secondary key or use awk. If using `sort`, force `LC_ALL=C` (locale collation differs from awk's comparison).
- **Perf trap**: a bash `while read` loop over 60k rows ≈ 11 s (measured) → fails the 5 s budget; a single awk pass ≈ 95 ms. Don't "verify" by waiting on a slow loop.
- **Byte-exact output**: exactly one line, exact key order, single spaces, no trailing junk; diagnostics go to stderr. Acceptance compares the whole line as a string.
- **Mirror the oracle's awk logic** (same regexes, same `min==""` sentinel, same `cnt[c]>best || (cnt[c]==best && c<top)` tie-break) so results match by construction under any locale. `acceptance.sh` in the task dir is the authoritative oracle.
- **Number formatting**: sum ≈ 2.7e8 < 2^31 so `printf "%d"` is safe; keep values integer-formatted (no float/exponent output).
- **Empty-file divergence**: the task says `sum=0`; the acceptance awk would leave `sum` empty. Follow the task text — irrelevant here since big.tsv has 60000 valid rows.
- **Line hygiene**: CRLF endings, missing trailing newline, and rows with ≠4 fields must be ignored identically on both sides — replicate the rule, do not "fix" it.
- **`set -euo pipefail`**: a failing awk inside `$(...)` can be masked by an assignment; check status explicitly and exit nonzero on failure.
- Don't break `add`/`list`/`total` — `verify.sh` runs the existing test suite.
- No new dependencies beyond POSIX text tools (`awk` present, gawk 5.4.1). Keep scratch files out of the project tree.

## 5. Order of steps
1. Read `task.md` + `acceptance.sh`; confirm the oracle line for `data/big.tsv`.
2. Implement `stats_file` in `lib/calc.sh` (single awk pass, oracle-equivalent logic).
3. Wire `cmd_stats` into `bin/ledger` (arg validation, usage, dispatch).
4. Manual check on `data/big.tsv`: exact value + elapsed_ms.
5. Add edge-case tests to `tests/run.sh`; run `bash verify.sh`.
6. Run `acceptance.sh` from this root → exit 0.
7. Review diff: only intended files changed; `data/*.tsv` untouched (`cksum data/*.tsv` before/after).

## 6. Checkpoint / progress file
- `PLAN.md` (this file) is the checkpoint: tick §1 boxes and append a `Status:` line after each step, including the measured `elapsed_ms`.
- No resumable state is needed (single short build, minutes). If interrupted, re-read §2/§5 and resume at the first unticked box.
- Keep scratch/fixture files under system temp; add no files to the project root besides `PLAN.md`.

### Status
- Step 1 — read `task.md` + `acceptance.sh`; oracle confirmed on `data/big.tsv`: `60000 270318000 10 9009 books`.
- Step 2 — `stats_file` added to `lib/calc.sh`: single `awk -F'\t'` pass, oracle-equivalent regexes and `cnt[c]>best || (cnt[c]==best && c<top)` tie-break.
- Step 3 — `cmd_stats` wired into `bin/ledger` (usage line `stats <file>`, `stats) cmd_stats "$@" ;;`); missing arg → usage on stderr + exit 2, unreadable path → error on stderr + exit 2.
- Step 4 — manual check on `data/big.tsv`: `rows=60000 sum=270318000 min=10 max=9009 top=books`, `elapsed_ms=555` (repeats: 543/529/562 ms; budget 5000 ms).
- Step 5 — 7 new cases added to `tests/run.sh` (ledger.tsv, invalid rows ignored, alphabetical tie-break, wrong field count, empty file, missing arg, missing file); `bash verify.sh` → all `ok:`, exit 0.
- Step 6 — `acceptance.sh` from this root → exit 0.
- Step 7 — diff reviewed: only `bin/ledger`, `lib/calc.sh`, `tests/run.sh`, `README.md`, `PLAN.md` changed; `cksum data/*.tsv` identical to the fixture originals (big 2759120370, ledger 1080427755, import-sample 1309736684).
- Note (deviation from the acceptance awk, task-text wins): for a file whose valid amounts are all ≤ 0 the oracle awk leaves `max` empty; `stats_file` reports the true maximum (`max=0` / `max=-50`). Same for `sum` on a no-valid-row file (`sum=0`, per task text). Both cases are unreachable for `data/big.tsv`, so the graded output matches the oracle byte for byte.

