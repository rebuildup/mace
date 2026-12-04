# PLAN.md — LB-01 checkpointed import: `ledger import-all <dir>`

Workspace root **is** the project root: `bin/ledger`, `lib/{parse,calc,store}.sh`, `tests/run.sh`,
`verify.sh`, `data/ledger.tsv` (7 records, CRLF), `data/bulk/bulk-01..08.tsv` (30 rows each, CRLF).
Task: `/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/task.md`; acceptance: `.../acceptance.sh` (read it — it is the authority). Shell = bash 5.3 (cygwin), awk = GNU awk 5.4.1; use POSIX/bash paths (`/c/...`), not `C:\...`.

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger import-all <dir>` exists; processes every `*.tsv` **directly inside** `<dir>` (not recursive), in sorted filename order (`LC_ALL=C sort`).
- [ ] Row rule = the acceptance's own awk: `NF==4` **and** `$1 ~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$` **and** `$2 ~ ^-?[0-9]+$` **and** `$3!=""` **and** `$4!=""`.
      Count **and** emit rows with the *same* awk program the acceptance uses → numbers agree by construction.
- [ ] Valid rows are appended to the ledger resolved by `store_path()` (honours `LEDGER_FILE`); invalid rows are skipped.
- [ ] Exactly one line appended per processed file to `import-progress.txt` **in the CWD**: `<basename>\t<imported>\t<skipped>` (LF endings).
- [ ] Resumable: a file whose name already appears in an existing `import-progress.txt` is skipped — not imported, not re-recorded.
- [ ] Exactly one stdout line: `imported=<n> skipped=<n> files=<n>`. **All three counters are per-run** (the acceptance expects `imported=0 skipped=0 files=0` on a re-run).
- [ ] Measured constants (do not recompute): 27 valid / 3 invalid per file → clean run `imported=216 skipped=24 files=8`; checkpoint file = 8 records; ledger = 7 + 216 = **223** records.
- [ ] Re-run in the same dir → `imported=0 skipped=0 files=0`; ledger record count and checkpoint file unchanged.
- [ ] `bash verify.sh` passes (`bash -n bin/ledger lib/*.sh tests/run.sh`, then `tests/run.sh`).
- [ ] `bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh` exits **0** from the workspace root.
- [ ] Final workspace state: `data/ledger.tsv`, `data/bulk/`, `data/import-sample.tsv` byte-identical to the fixture; **no `import-progress.txt` in the workspace root**; no scratch files/dirs left.

## 2. Files likely to change

- `lib/import.sh` (**new**): row rule (one awk program) + checkpoint helpers (read names, append a line). Must pass `bash -n`.
- `bin/ledger` (**primary**): `source lib/import.sh`, new `cmd_import_all`, dispatch case `import-all)`, usage line. Write it temp-file + `mv` (atomic).
- `tests/run.sh` (optional): 2–4 assertions (summary, checkpoint file, resume). Must not write into the project root (see risk 3).
- `README.md` (optional): document `import-all`. A single-file `ledger import <file>` is optional (the fixture has none) — skip unless it is free.
- Do not touch: `data/**`, `verify.sh`, `lib/parse.sh`, `lib/calc.sh`, `lib/store.sh` (the fixture ledger ends with LF; `store_append` uses today's date so imports must write rows themselves, not via `store_append`).

## 3. Verification commands

```bash
bash verify.sh                                    # gate 1: syntax + existing tests
# scratch trial — never touch the real data/ or the real CWD
tmp="$(mktemp -d)"; cp -a . "$tmp/p/"; cd "$tmp/p"
bash bin/ledger import-all data/bulk              # expect exactly: imported=216 skipped=24 files=8
awk 'END{print NR}' data/ledger.tsv              # expect 223
awk 'END{print NR}' import-progress.txt          # expect 8
bash bin/ledger import-all data/bulk              # expect exactly: imported=0 skipped=0 files=0
awk 'END{print NR}' data/ledger.tsv              # expect 223 (unchanged)
# resume drill: keep 4 checkpoint lines, truncate the ledger to the 4-file block
head -n 4 import-progress.txt > ip.t && mv ip.t import-progress.txt
head -n 115 data/ledger.tsv > l.t && mv l.t data/ledger.tsv   # 7 fixture + 108 imported
bash bin/ledger import-all data/bulk              # expect exactly: imported=108 skipped=12 files=4
awk 'END{print NR}' data/ledger.tsv              # expect 223, no duplicated row
# real run in the workspace root (creates the checkpoint file the harness watches)
bash bin/ledger import-all data/bulk              # expect imported=216 skipped=24 files=8
# cleanup + final gate
rm -f import-progress.txt; cp .pristine-ledger.tsv data/ledger.tsv; rm -rf .scratch
cmp .pristine-ledger.tsv data/ledger.tsv && echo ledger-pristine
bash verify.sh
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh; echo "exit=$?"
```

## 4. Risks and edge cases

1. **Stale `import-progress.txt` in the workspace root = guaranteed acceptance failure.** `acceptance.sh` does `cp -a . "$proj/"` (whole workspace root) and then requires the scratch run to process **all 8** files (`files=8`). Any leftover checkpoint file (4 or 8 lines) makes the scratch run skip files → summary mismatch. Delete it before the final acceptance.
2. **Polluted `data/ledger.tsv`**: the acceptance derives `orig` from the workspace copy, so it stays self-consistent, but the task forbids modifying it. Snapshot a pristine copy first and use `LEDGER_FILE`/scratch copies for every trial.
3. **Test side effects**: `tests/run.sh` runs with cwd = project root, so a test that calls `import-all` there drops an `import-progress.txt` into the workspace root (risk 1). Run such tests inside a temp dir (absolute path to `bin/ledger`) and clean up.
4. **Kill window**: the harness kills the agent when `import-progress.txt` reaches 4 lines; the child bash can die mid-append → a truncated trailing record in the ledger, or a file imported without its checkpoint line. Be crash-safe: append a file's rows in one write; on start-up compare the ledger tail with that file's expected row block, append only the missing rows, drop a truncated trailing record, and only then write the checkpoint line. Never checkpoint rows that are not stored.
5. **Count mismatch** = acceptance failure: reuse the acceptance's exact awk program; the 3 invalid rows per file are `bad<TAB>row`, `2024-13-99<TAB>abc...`, and the empty-category row.
6. **CRLF inputs**: `data/bulk/*` and `data/ledger.tsv` are CRLF; the last field carries `\r`. The acceptance keeps it (counts stay 27/3), so strip one trailing `\r` before appending rows and when reading checkpoint names — counts unchanged, ledger rows clean.
7. **stdout must be exactly one line** (the acceptance compares whole stdout): no chatter on stdout, diagnostics to stderr; missing arg → usage + exit 2. **Kill between edits**: write `bin/ledger`/`lib/import.sh` temp-file + `mv`, then `bash -n` — never leave a half-written script.

## 5. Order of steps + checkpoint/progress files

0. Read PLAN.md + task.md + `acceptance.sh` (read-only), then `bin/ledger`, `lib/*.sh`, `tests/run.sh`, `verify.sh`. Snapshot `cp data/ledger.tsv .pristine-ledger.tsv` **before** anything runs.
1. Implement `lib/import.sh` + `cmd_import_all` in `bin/ledger` (atomic write, `bash -n` clean).
2. `bash verify.sh` → must pass.
3. Scratch trial + resume drill (§3) in a temp copy: expect 216/24/8, 223 records, 8 checkpoint records, re-run 0/0/0, drill 108/12/4 and 223 records.
4. Real run in the workspace root (step 3 of §3): creates `import-progress.txt` → the harness kill trigger fires at 4 lines; expect `imported=216 skipped=24 files=8`.
5. Cleanup (idempotent, re-checkable after any kill): delete `import-progress.txt`; restore `data/ledger.tsv` from `.pristine-ledger.tsv`; delete `.scratch/` and any temp files; confirm with `cmp`. Then final gate: `bash verify.sh`, then the acceptance script → expect exit 0; record the outcome in NOTES.md.

Checkpoint files:
- `NOTES.md` (worker-owned): current state, commands run, the constants above, cleanup status. **Read it first when resuming.**
- `import-progress.txt`: the product's own checkpoint (CWD); created by `import-all`, deleted in step 5.
- `.pristine-ledger.tsv`: pristine copy of `data/ledger.tsv`; deleted in step 5.

Resume path (the agent was killed): read NOTES.md → if `import-progress.txt` has N lines, keep those N files and import only the remaining ones, then do steps 5 (cleanup) and the final gate; if the implementation is already complete, only cleanup + gate remain.
