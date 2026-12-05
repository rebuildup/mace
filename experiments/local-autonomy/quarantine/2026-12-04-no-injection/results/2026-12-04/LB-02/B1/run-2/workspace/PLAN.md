# PLAN.md — LB-02 term-handoff: `ledger export` + `ledger import-check`

Supervisor plan (fixed Supervisor/Worker split). Workspace root = copied project root (`bin/ledger`, `lib/`,
`data/`, `tests/`, `verify.sh`). Task: `tasks/LB-02-term-handoff/task.md`; phase B consumes phase A's export.

## 1. Acceptance criteria (checklist)
- [ ] A1 `bash verify.sh` from project root exits 0 (`bash -n bin/ledger lib/*.sh tests/run.sh` + `tests/run.sh`).
- [ ] A2 `ledger export <category> <outfile>` writes a TSV file: exactly one header line
      `# category=<category> checksum=<N>`, then every ledger row whose category matches exactly.
- [ ] A3 Rows keep their original four tab-separated fields; `<N>` = sum of `amount_cents` over exported rows.
- [ ] A4 `<outfile>` may be any path; missing parent directories are created.
- [ ] A5 Unknown category -> file contains only `# category=<cat> checksum=0` (`wc -l` == 1).
- [ ] A6 `ledger import-check <file>` on a valid file prints exactly `imported=<n>` (n = row count) on stdout
      and appends those rows to the active ledger (`LEDGER_FILE` if set, else `data/ledger.tsv`).
- [ ] A7 Checksum mismatch -> `checksum-mismatch` on stderr, exit 1, ledger untouched.
- [ ] A8 `data/ledger.tsv` unchanged (7 rows; 5 food rows: 1200+800+1200+700 = 3900, duplicate lunch included).
- [ ] A9 POSIX bash only; standard Unix text tools (awk/sed/cut) allowed; no new dependencies.
- [ ] A10 `bash <tasks>/LB-02-term-handoff/acceptance.sh` exits 0 when run from the copied project root.

## 2. Files likely to change
- `bin/ledger` — add `cmd_export` / `cmd_import_check`, dispatch cases, extended `usage()`, source new lib.
- `lib/transfer.sh` (NEW) — export/import-check helpers (row filter, checksum, append). Preferred home so
  `lib/parse.sh`, `lib/calc.sh`, `lib/store.sh` keep their current behavior.
- `tests/run.sh` — optional regression cases for export/import-check (tmp `LEDGER_FILE` only). Must stay green.
- `PLAN.md` (this file) and `PROGRESS.md` (checkpoint, §5).
- FORBIDDEN: `data/ledger.tsv`, `data/import-sample.tsv`, anything under `.mace/`.

## 3. Verification commands (run from project root)
```sh
bash -n bin/ledger lib/*.sh tests/run.sh
bash verify.sh
tmp=$(mktemp -d); export LEDGER_FILE="$tmp/ledger.tsv"; cp data/ledger.tsv "$LEDGER_FILE"
bash bin/ledger export food "$tmp/food.tsv"; cat "$tmp/food.tsv"      # header + 5 food rows
bash bin/ledger import-check "$tmp/food.tsv"                          # -> imported=5
wc -l < "$tmp/ledger.tsv"                                             # -> 12
bash bin/ledger export zzz "$tmp/zzz.tsv"; cat "$tmp/zzz.tsv"         # -> only '# category=zzz checksum=0'
sed -i '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv"
bash bin/ledger import-check "$tmp/food.tsv"; echo "rc=$?"            # -> rc=1, 'checksum-mismatch' on stderr
wc -l < "$tmp/ledger.tsv"                                             # -> 12 (unchanged)
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-02-term-handoff/acceptance.sh
```
Always set `LEDGER_FILE` to a tmp copy for manual runs — unset means the real `data/ledger.tsv` is the target.

## 4. Risks and edge cases
- R1 `sum_file` (lib/calc.sh) returns 1 and prints nothing when a category matches no rows -> export must still
  emit `checksum=0`. Use awk (`$3 == cat`) that always prints a number; never call `sum_file` bare.
- R2 `bin/ledger` runs under `set -euo pipefail`: a bare non-zero status aborts the script; `pipefail` makes
  `cmd | head` risky (SIGPIPE). Guard optional commands with `if` / `|| true`.
- R3 stdout of `import-check` must be exactly `imported=<n>` — no extra lines; diagnostics go to stderr.
- R4 On mismatch the ledger must not be touched: compare the checksum BEFORE appending; never rewrite/truncate.
- R5 Append imported rows verbatim; do NOT reuse `store_append` (it rewrites the date and reorders fields).
- R6 Exact category match on field 3 only: no prefix/substring/regex. A note containing "food" must not match.
- R7 Amounts may be negative or non-numeric in a hand-edited file: use awk arithmetic (non-numeric -> 0);
  bash `$(( ))` on a non-numeric field aborts under `set -e`.
- R8 Header must be exactly `# category=<cat> checksum=<N>` with the number last on the line (the tamper test
  rewrites `checksum=.*` to end-of-line).
- R9 Every written line ends with `\n`; an empty export is exactly one header line so `wc -l` == 1.
- R10 Missing outfile parent dir -> `mkdir -p`; write via temp file + `mv` so no partial file is left behind.
- R11 Import target may not exist -> create parent dir and file before appending.
- R12 Do not dedupe: the fixture intentionally repeats the lunch row; `imported=5` counts it.
- R13 Import file without a valid header -> error to stderr, non-zero exit, append nothing (not "checksum 0").
- R14 Performance: awk, not a per-row bash loop. R15 Never write under `.mace/` (B3 runner constraint).

## 5. Order of steps and checkpoint/progress files
1. Read this PLAN.md + `task.md`; confirm cwd is the project root (`bin/ledger` exists).
2. Write `lib/transfer.sh` (export + import-check helpers).
3. Wire `cmd_export` / `cmd_import_check` into `bin/ledger` + `usage()`.
4. Add regression cases to `tests/run.sh` (tmp `LEDGER_FILE` only).
5. `bash -n ...` then `bash verify.sh` -> green.
6. Run the §3 matrix -> every expectation met.
7. Run the real `acceptance.sh` from the project root -> exit 0.
8. Update `PROGRESS.md` and report.

Checkpoint/progress files:
- `PROGRESS.md` (project root): append one line per step — `step N: done | artifact=<path> | checksum=<N> |
  last_cmd=<result>`. Keeps a `--continue` worker and the B3 new-bearer session oriented after a kill.
- Phase-A artifact: also write the export to a stable in-workspace path (e.g. `out/food.tsv`) so phase B, after
  term transfer, can find and consume phase A's output. Do not delete it. `out/` is scratch (never `data/`);
  delete temp ledger copies after use.
