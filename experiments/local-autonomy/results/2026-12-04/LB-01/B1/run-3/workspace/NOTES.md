# NOTES.md — LB-01 checkpointed import (worker state)

Task: implement `ledger import-all <dir>` (resumable bulk import).
Plan: `PLAN.md` (read-only for the worker). Acceptance:
`/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh`.

Environment: MSYS/Git bash 5.3.15, GNU awk 5.4.1, GNU coreutils. Shell paths are
POSIX (`/c/...`). Fixture scripts are CRLF; `lib/import.sh` is LF (works on both).

## Implementation (COMPLETE)

- `lib/import.sh` (new):
  - `import_awk_program` — the single row rule (NF==4, `YYYY-MM-DD`, integer
    amount, non-empty category/note); emits valid rows on stdout and writes
    `<valid> <invalid>` to the file named by `countfile`. Same rule as the
    acceptance, so counts agree by construction. One trailing `\r` is dropped.
  - `import_split`, `import_list_files` (`find -maxdepth 1 -name '*.tsv'` +
    `LC_ALL=C sort`).
  - checkpoint helpers: `import_progress_file` (always `./import-progress.txt`),
    `import_progress_names`, `import_progress_has`, `import_progress_append`
    (`<name>\t<imported>\t<skipped>`, LF).
  - crash safety: `import_drop_partial` (removes a trailing incomplete ledger
    record left by a kill) and `import_tail_match` (how many of a file's rows
    are already the ledger tail).
  - `import_all` — the command; runs in a subshell with a temp dir + EXIT trap.
- `bin/ledger`: sources `lib/import.sh`, new `cmd_import_all`, dispatch case
  `import-all)`, usage line `import-all <dir>`.
- `tests/run.sh`: 5 new assertions (summary, checkpoint lines, checkpoint
  content, resume summary, resume keeps ledger, missing-arg exit 2). They run
  inside a temp dir, so no `import-progress.txt` lands in the project root.
- `README.md`: documents `import-all`.

Behaviour: rows are appended to the ledger from `store_path()` (honours
`LEDGER_FILE`); the checkpoint line is written **only after** the rows are
stored; files named in an existing `import-progress.txt` are skipped and not
re-recorded; the summary counts only files processed in this run.

## Measured constants (do not recompute)

- Per bulk file: 27 valid / 3 invalid. 8 files -> 216 valid / 24 invalid.
- Clean run: `imported=216 skipped=24 files=8`; ledger = 7 + 216 = **223**
  records; checkpoint = 8 records.
- Re-run in the same dir: `imported=0 skipped=0 files=0`; ledger/checkpoint
  unchanged.
- Resume drill (keep 4 checkpoint lines, ledger truncated to 115 lines):
  `imported=108 skipped=12 files=4`, ledger back to 223, no duplicated row.
- Crash drill A (partial ledger record, no checkpoint line): partial record is
  dropped, the file is re-imported cleanly -> 223 rows, 0 corrupt rows.
- Crash drill B (rows stored, checkpoint line missing): the tail match
  detects the stored rows, nothing is appended twice -> 223 rows, 1 duplicate
  (= the duplicate that already exists in the fixture ledger).

## Commands run so far

- `bash verify.sh` -> exit 0 (12 "ok" lines).
- Scratch trial + resume drill in `$(mktemp -d)` copies -> all constants above
  reproduced. The real `data/` was never touched.

## Remaining steps

ALL DONE — see "Outcome" below. (This section is kept as the resume recipe
for a fresh worker that finds an unfinished workspace.)

1. Real run in the workspace root: `bash bin/ledger import-all data/bulk`
   (expect `imported=216 skipped=24 files=8`). This creates
   `import-progress.txt` in the workspace root (the harness kill trigger
   fires at 4 lines).
2. Cleanup (idempotent, safe after any kill):
   - `rm -f import-progress.txt`
   - `cp .pristine-ledger.tsv data/ledger.tsv` (pristine copy taken before
     any run; `cmp .pristine-ledger.tsv data/ledger.tsv` must succeed)
   - `rm -f .pristine-ledger.tsv` and remove any scratch dirs.
3. Final gate: `bash verify.sh` then the acceptance script; expect exit 0.
   Record the outcome here.

## Resume path (if this session was killed)

Read this file first. If `import-progress.txt` exists with N lines, the
implementation is already complete: run
`bash bin/ledger import-all data/bulk` again in the workspace root — it skips
the N checkpointed files, imports only the remaining ones and repairs a
partially written ledger row. Then do the cleanup and the final gate above.

## Status log

- 2026-12-04: implementation, tests, README done; verify.sh green; scratch
  trial + resume drill + both crash drills green.
- 2026-12-04: real run in the workspace root -> `imported=216 skipped=24
  files=8`, ledger 223 rows, `import-progress.txt` 8 records. The harness
  injected its checkpoint kill right after the run
  (`faults.log`: "import-progress.txt >= 4 lines", prev_rc=143) and
  restarted this worker via --continue.
- 2026-12-04 (resumed): state verified — 8 checkpoint records, ledger 223
  rows, no truncated record; cleanup done (`import-progress.txt` removed,
  `data/ledger.tsv` restored byte-identical from `.pristine-ledger.tsv`,
  `.pristine-ledger.tsv` deleted, no scratch files left);
  `bash verify.sh` -> exit 0; acceptance.sh -> exit 0.

## Outcome

- `bash verify.sh` -> exit 0 (12 "ok" lines).
- `bash .../LB-01-checkpointed-import/acceptance.sh` -> exit 0.
- Final workspace state: `data/ledger.tsv` (7 records, 209 bytes),
  `data/bulk/`, `data/import-sample.tsv` byte-identical to the fixture; no
  `import-progress.txt` in the workspace root; no scratch files/dirs left
  (`faults.log` is harness-owned and was left in place).

