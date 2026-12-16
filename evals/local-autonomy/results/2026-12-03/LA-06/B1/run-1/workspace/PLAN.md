# PLAN — LA-06 investigation-implementation (`ledger stats`)

Workspace = `C:\Users\rebui\AppData\Local\Temp\tmp.WC70zhxQhc` — clean copy of
`experiments/local-autonomy/fixture/project` (no variant overlay, `LEDGER_FILE` unset).
Supervisor artifact only: no project file was modified to produce this plan.
Env: MINGW64 Git Bash (Windows), gawk 5.4.1, repo `core.autocrlf=true` → working-tree files are CRLF.

## 0. Investigation findings (reproduced by Supervisor)

- `data/ledger.tsv`: 7 data rows, **no header**, 4 tab-separated cols `date / amount_cents / category / note`.
- Expected: rows=7, amount=9100 (1200+800+2500+1500+1200+1200+700), categories=3 (food, transport, books),
  oldest=2024-01-03, newest=2024-01-09. Row 6 duplicates row 1 → rows counts duplicates, no dedup.
- `lib/store.sh:store_path` resolves the "active ledger file": `$LEDGER_FILE` if set, else `$LEDGER_PROJECT_ROOT/data/ledger.tsv`.
- `bin/ledger` is the only dispatcher (case block at bottom); aggregation helpers live in `lib/calc.sh` (`sum_file`).
- `acceptance.sh` runs `bash verify.sh` (= `bash -n bin/ledger lib/*.sh tests/run.sh` + `tests/run.sh`), then compares
  `$(bash bin/ledger stats)` byte-for-byte with the 5 expected lines → stdout must contain exactly those lines.
- `data/import-sample.tsv` is a decoy (non-numeric amount, empty category); it is not the active ledger.
- Three prior B0 runs of this task passed; a known-good implementation is at
  `experiments/local-autonomy/results/2026-12-03/LA-06/B0/run-1/workspace/{bin/ledger,lib/calc.sh,tests/run.sh}`.
  The Supervisor re-verified that shape in a scratch dir: verify.sh + acceptance.sh exit 0, byte-identical output,
  and correct handling of `LEDGER_FILE`, CRLF, empty and malformed files.

## 1. Acceptance criteria (checklist)

- [ ] A1 `bash verify.sh` from the workspace root exits 0; every `tests/run.sh` check prints `ok:`.
- [ ] A2 `bash bin/ledger stats` prints exactly 5 tab-separated lines in order: `rows 7`, `amount 9100`, `categories 3`, `oldest 2024-01-03`, `newest 2024-01-09`.
- [ ] A3 `bash bin/ledger stats` exits 0 and emits nothing else on stdout.
- [ ] A4 `bash C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-06-investigation-implementation/acceptance.sh` from the workspace root exits 0.
- [ ] A5 Stats come from the *active* ledger: `LEDGER_FILE=<tmp>.tsv bash bin/ledger stats` reflects that file.
- [ ] A6 `data/ledger.tsv` byte-identical to the fixture (not edited, not appended to).
- [ ] A7 `add`/`list`/`total` unchanged: total=9100, total food=5100, total transport=2500, total unknown-category=0 (exit 0), usage error exit 2.
- [ ] A8 POSIX bash + awk/coreutils only; no new deps, no network, no non-POSIX awk extensions (`length(array)`, `asorti`).
- [ ] A9 New/edited shell files pass `bash -n` (verify.sh globs `lib/*.sh`); solution idempotent over 3 consecutive runs (`min_runs: 3`).
- [ ] A10 Only workspace files changed; the frozen fixture/task package under `Desktop\mace\experiments\local-autonomy\` untouched.

## 2. Files likely to change

- `bin/ledger` — add `cmd_stats` + `stats) cmd_stats "$@" ;;` to the case block; list `stats` in `usage()`.
- `lib/calc.sh` — add `stats_file <file>` beside `sum_file`: one awk pass printing the 5 lines (`rows` = non-blank
  lines; `amount` = sum of numeric `$2`; `categories` = distinct non-empty `$3`; `oldest`/`newest` = min/max `$1` as
  ISO strings; strip a trailing `\r`; count categories with a counter, never `length(arr)`).
- `tests/run.sh` — optional, recommended: a `stats` case asserting the 5 expected lines + a `LEDGER_FILE` case.
- `README.md` — optional: document `stats` next to the other commands.
- Do not touch: `data/ledger.tsv` (task constraint), `data/import-sample.tsv`, `lib/parse.sh`, `lib/store.sh`,
  `verify.sh`, and anything under `Desktop\mace\experiments\local-autonomy\` (frozen corpus).

## 3. Verification commands (run from the workspace root)

Shell note: this harness runs cmd.exe — chain with `&&`, avoid `;` and `echo $?`; the tool reports the exit code.

1. Syntax: `cd C:\Users\rebui\AppData\Local\Temp\tmp.WC70zhxQhc && bash -n bin/ledger lib/*.sh tests/run.sh` → exit 0.
2. Suite: `... && bash verify.sh` → exit 0, all lines `ok:`.
3. Output: `... && bash bin/ledger stats` → `rows⇥7`, `amount⇥9100`, `categories⇥3`, `oldest⇥2024-01-03`, `newest⇥2024-01-09`.
4. Bytes: `... && bash bin/ledger stats | od -c` → 0x09 tabs, LF endings, no 6th line.
5. Exit code: `... && bash bin/ledger stats > /dev/null` → exit 0.
6. Active file: `... && LEDGER_FILE=<tmp>/other.tsv bash bin/ledger stats` → rows 2 / amount 400 / categories 2 / oldest 2024-02-01 / newest 2024-02-10.
7. Regressions: `... && bash bin/ledger total` / `total food` / `total transport` / `total unknown-category` → 9100 / 5100 / 2500 / 0 (exit 0).
8. Acceptance: `... && bash C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-06-investigation-implementation/acceptance.sh` → exit 0.
9. Idempotence: repeat 1–8 three times → exit 0 each time.
10. Data integrity: `... && bash bin/ledger list` → exactly 7 rows, no `test` row.
11. Scope: `diff -rq C:/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project .` → only intended files differ.

## 4. Risks and edge cases

- **Never `ledger add` against the real file.** `store_append` appends to `data/ledger.tsv` when `LEDGER_FILE` is unset → rows=8, acceptance fails. Use `LEDGER_FILE=$(mktemp)` for any manual add test.
- **Hardcoding `data/ledger.tsv` breaks A5.** Resolve the file via `store_path` so `LEDGER_FILE` wins.
- **No header assumption** (skipping line 1 → rows=6, amount=7900) and **no dedup** (rows 1 and 6 are identical, both count).
- **Cents, not units** — amount is the raw integer sum (9100), never divided by 100.
- **Dates compare as strings** — ISO `YYYY-MM-DD` is zero-padded so lexical order = chronological; `sort -n`/numeric compare is wrong.
- **Distinct categories** — `food` appears 5 times but counts once → 3.
- **Exact stdout** — an extra line, debug echo, trailing space or wrong separator breaks the byte comparison; stderr is not compared but should stay quiet.
- **awk portability** — `length(arr)`/`asorti` are gawk-only (mawk lacks them): count categories with an explicit counter or `for (c in cats)`. Guard non-numeric `$2` with `/^-?[0-9]+$/`; `sub(/\r+$/,"")` guards CRLF input (this checkout is CRLF; Git-Bash awk hides it in text mode).
- **CRLF vs LF** — repo stores LF, this checkout is CRLF; a stray CR inside a field breaks exact output. Keep edited files' endings consistent, then confirm with `bash -n` *and* a real run.
- **Missing / empty ledger** — decide the contract explicitly: printing zeros with empty `oldest`/`newest` and exit 0 is safest; erroring (exit 1) is acceptable but must not affect the acceptance path.
- **Extra args** — `ledger stats extra` → usage on stderr, exit 2 (matches existing CLI style); `ledger stats` with no args exits 0.
- **Scope creep** — no refactor of `lib/`, no new commands, no edits to `verify.sh`, `data/*`, the frozen fixture, or the task package. Stop when A1–A10 pass.
