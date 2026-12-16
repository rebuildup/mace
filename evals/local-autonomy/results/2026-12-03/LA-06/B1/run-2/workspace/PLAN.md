# PLAN — LA-06 `ledger stats` (investigation-implementation)

Workspace: `C:\Users\rebui\AppData\Local\Temp\tmp.OeI5BRwxx1` — clean copy of
`experiments/local-autonomy/fixture/project` (byte-identical, no variant overlay); supervisor artifact only, no project
file modified. Env: MINGW64 Git Bash 5.3.15, GNU Awk 5.4.1; `core.autocrlf=true` → checkout is **CRLF**, repo is LF.

## 0. Investigation findings

- `data/ledger.tsv`: 7 rows, **no header**, 4 tab-separated cols `date / amount_cents / category / note`; rows 1
  and 6 are identical (duplicate counts twice); every line is **CRLF**-terminated.
- Expected: rows=7, amount=9100 (1200+800+2500+1500+1200+1200+700), categories=3 (food, transport, books),
  oldest=2024-01-03, newest=2024-01-09.
- `lib/store.sh:store_path` resolves the "active ledger file": `$LEDGER_FILE` if set, else
  `$LEDGER_PROJECT_ROOT/data/ledger.tsv`; `bin/ledger` sets `LEDGER_PROJECT_ROOT` from its own location.
- `bin/ledger` is the only dispatcher (`case` block at the bottom); helpers live in `lib/calc.sh` (`sum_file`), `lib/store.sh`, `lib/parse.sh`.
- `acceptance.sh` runs `bash verify.sh` (= `bash -n bin/ledger lib/*.sh tests/run.sh` + `tests/run.sh`), then
  compares `$(bash bin/ledger stats)` **byte-for-byte** with the 5 expected lines (67 bytes, no trailing blank).
- `data/import-sample.tsv` is a decoy (non-numeric amount, empty category), not the active ledger. Baselines
  measured here: `total`=9100, `total food`=5100, `total transport`=2500, `total books`=1500, `total unknown`=0,
  `list`=7 rows, usage error exit 2.

## 1. Acceptance criteria (checklist)

- [ ] A1 `bash verify.sh` from the workspace root exits 0; every `tests/run.sh` line prints `ok:`.
- [ ] A2 `bash bin/ledger stats` prints exactly 5 tab-separated lines, in order: `rows⇥7`, `amount⇥9100`, `categories⇥3`, `oldest⇥2024-01-03`, `newest⇥2024-01-09`.
- [ ] A3 `bash bin/ledger stats` exits 0 and writes nothing else to stdout (stderr should stay quiet too).
- [ ] A4 `bash <tasks>/LA-06-investigation-implementation/acceptance.sh` from the workspace root exits 0.
- [ ] A5 Stats come from the **active** ledger: `LEDGER_FILE=<tmp>.tsv bash bin/ledger stats` reflects that file.
- [ ] A6 `data/ledger.tsv` byte-identical to the fixture (not edited, not appended to).
- [ ] A7 `add`/`list`/`total` behaviour unchanged (values in §0; usage error still exit 2).
- [ ] A8 POSIX bash + standard Unix text tools only; no new deps, no network, no gawk-only extensions.
- [ ] A9 Edited/new shell files pass `bash -n` (verify.sh globs `lib/*.sh`); result stable over 3 runs (`min_runs: 3`).
- [ ] A10 Only workspace files changed; the frozen task package under `Desktop\mace\experiments\local-autonomy\` untouched.

## 2. Files likely to change

- `bin/ledger` — add `cmd_stats`; register `stats) cmd_stats "$@" ;;` in the `case` block; list `stats` in `usage()`.
- `lib/calc.sh` — add `stats_file <file>` next to `sum_file`: one `awk` pass printing the 5 lines (`rows` = non-blank
  records; `amount` = sum of numeric `$2`; `categories` = distinct non-empty `$3`; `oldest`/`newest` = min/max of `$1`
  as ISO strings). Strip a trailing `\r`; count categories with a counter or `for (c in cats)` — never `length(arr)`/`asorti`.
- `tests/run.sh` — recommended: a `stats` case asserting the 5 exact lines, plus a `LEDGER_FILE` case.
- `README.md` — optional: document `stats` alongside the other commands.
- Do not touch: `data/ledger.tsv` (explicit constraint), `data/import-sample.tsv`, `lib/parse.sh`, `lib/store.sh`,
  `verify.sh`, or anything under the frozen corpus directory.

## 3. Verification commands (from the workspace root)

1. Syntax (this harness drives cmd.exe — chain with `&&`, avoid `;` and `echo $?`): `cd C:\Users\rebui\AppData\Local\Temp\tmp.OeI5BRwxx1 && bash -n bin/ledger lib/*.sh tests/run.sh` → exit 0.
2. Suite: `... && bash verify.sh` → exit 0, all lines `ok:`.
3. Output: `... && bash bin/ledger stats` → the 5 tab-separated lines of A2; `... && bash bin/ledger stats | od -c`
   → 0x09 tabs, LF endings, no 6th line.
4. Exit code: `... && bash bin/ledger stats > NUL` → exit 0.
5. Active file: write a 2-row temp TSV (`2024-02-01⇥100⇥food⇥x`, `2024-02-10⇥300⇥books⇥y`), then
   `... && LEDGER_FILE=<tmp>\o.tsv bash bin/ledger stats` → rows 2 / amount 400 / categories 2 / oldest 2024-02-01 / newest 2024-02-10.
6. Regressions: `... && bash bin/ledger total` / `total food` / `total transport` → 9100 / 5100 / 2500.
7. Acceptance: `... && bash C:\Users\rebui\Desktop\mace\experiments\local-autonomy\tasks\LA-06-investigation-implementation\acceptance.sh` → exit 0.
8. Data integrity: `... && bash bin/ledger list` → exactly 7 rows, no `test` row.
9. Scope: `... && diff -r C:/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project .` → only intended files differ.

## 4. Risks and edge cases

- **Never `ledger add` against the real file** — `store_append` writes to `data/ledger.tsv` when `LEDGER_FILE` is
  unset → rows=8 and acceptance fails. Use `LEDGER_FILE=$(mktemp)` for any manual add test.
- **Hardcoding `data/ledger.tsv` breaks A5** — resolve the path via `store_path` so `LEDGER_FILE` wins.
- **CRLF in the checkout** — `data/ledger.tsv` and every shell file are CRLF, while `ledger add` appends LF-only
  rows, so a ledger can legitimately be mixed. Strip a trailing `\r` before parsing, else the last column is
  polluted and a 3-column row yields a dirty category. Keep edited shell files internally consistent — a stray
  `\r` mid-file breaks bash parsing (`bash -n` catches it).
- **No header assumption** (dropping line 1 → rows=6, amount=7900) and **no dedup** (rows 1 and 6 are identical; both count).
- **Semantics** — `amount` is the raw integer sum in cents (9100), never divided by 100; ISO `YYYY-MM-DD` dates
  compare as strings (lexical = chronological; numeric compare is wrong); `food` appears 5 times but counts once → 3.
- **Exact stdout** — an extra line, debug echo, trailing space or a wrong separator breaks the byte comparison;
  `ledger stats extra` should print usage on stderr and exit 2 (existing CLI style), `ledger stats` alone exits 0.
- **awk portability** — `length(arr)`/`asorti` are gawk-only; guard non-numeric `$2` with `/^-?[0-9]+$/`; `set -euo
  pipefail` is active in `bin/ledger`, so helpers must not return non-zero on the success path.
- **Empty / missing ledger** — pick a contract: zeros with empty `oldest`/`newest` and exit 0 is safest; erroring
  (exit 1) is acceptable only if it cannot affect the acceptance path.
- **Scope creep** — no refactor of `lib/`, no new commands, no edits to `verify.sh`, `data/*`, the frozen fixture,
  or the task package. Stop when A1–A10 pass.
