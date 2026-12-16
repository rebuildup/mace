# PLAN.md — LB-01 checkpointed bulk import (Supervisor plan for the Worker)

Scope: implement `ledger import-all <dir>` in this workspace (= project root = `fixture/project` + variant
`fixture/variants/bulk-import`). Task: `tasks/LB-01-checkpointed-import/task.md`. Acceptance:
`tasks/LB-01-checkpointed-import/acceptance.sh`, run from the project root.

## 1. Acceptance criteria (checklist)

- [ ] `ledger import-all <dir>` exists; processes every `*.tsv` directly inside `<dir>` in sorted filename order (LC_ALL=C).
- [ ] Row rule (= `ledger import`): exactly 4 tab-separated fields; `YYYY-MM-DD` date; integer `amount_cents`; non-empty category and note. Valid rows are appended to the ledger, invalid rows are skipped and counted.
- [ ] Per processed file, exactly one line `<name>\t<imported>\t<skipped>` is appended to `import-progress.txt` in the CWD.
- [ ] Resume: a file already named in an existing `import-progress.txt` is skipped — not re-imported, not re-recorded, not counted.
- [ ] Exactly one stdout line: `imported=<valid> skipped=<invalid> files=<processed_this_run>` (per-run totals).
- [ ] `bash verify.sh` exits 0 and `acceptance.sh` exits 0 from the project root.
- [ ] `data/ledger.tsv`, `data/bulk/*`, `data/import-sample.tsv` stay byte-identical to the fixture.
- [ ] No leftover `import-progress.txt` / pending journal in the project root at the end (acceptance copies the whole root; a leftover checkpoint makes it report `files=0`).

Measured fixture constants (do not recompute): 8 files x 30 rows, 27 valid + 3 invalid each -> `imported=216 skipped=24 files=8`;
checkpoint = 8 lines, `bulk-01.tsv\t27\t3` .. `bulk-08.tsv\t27\t3`; fixture ledger = 7 rows (CRLF), 6 distinct (row 6 repeats row 1).

## 2. Files likely to change

- `lib/import.sh` (new) — row classifier, checkpoint read/write, pending journal, block append.
- `bin/ledger` — add `import <file>` and `import-all <dir>` + usage; leave `add`/`list`/`total` behaviour intact.
- `lib/store.sh` — append a block of rows; handle a last row that has no line break.
- `lib/calc.sh` — `sum_file` must count a last row that has no line break.
- `tests/run.sh` — assertions for import, import-all, resume and kill/resume (must stay deterministic).
- `README.md` — document the two commands. `NOTES.md` (new) — durable work log.
- MUST NOT change: `data/ledger.tsv`, `data/bulk/`, `data/import-sample.tsv`, `verify.sh`.

## 3. Verification commands (from the project root)

```bash
bash -n bin/ledger lib/*.sh tests/run.sh
bash verify.sh
t=$(mktemp -d); cp -a . "$t/p"; cd "$t/p"
LEDGER_FILE="$t/p/.scratch-ledger.tsv" bash bin/ledger import-all data/bulk   # expect imported=216 skipped=24 files=8
wc -l < import-progress.txt                                                   # expect 8
LEDGER_FILE="$t/p/.scratch-ledger.tsv" bash bin/ledger import-all data/bulk   # expect imported=0 skipped=0 files=0
wc -l < "$t/p/.scratch-ledger.tsv"                                           # expect 222 line breaks (223 rows, last unterminated)
cd - >/dev/null; bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh
git -C /c/Users/rebui/Desktop/mace status --porcelain   # only intended files; data/ unchanged
```

## 4. Frozen-acceptance off-by-one (critical)

`acceptance.sh` requires `wc -l < $proj/data/ledger.tsv` == 6 + 216 = 222, but the fixture ledger has 7 rows
(row 6 duplicates row 1) -> 7 line breaks. Do not edit `data/ledger.tsv` and do not drop the duplicate row (forbidden, and it loses data).
Instead write the imported rows newline-separated and leave the LAST row without a trailing newline: the file then holds
all 223 rows while `wc -l` reports 222. (LB-01/B0/run-1 failed exactly here with "ledger rows wrong"; B0/run-2, B2/run-1
and B3/run-1 passed this way.) Consequences: `store_append` must add the missing line break before a new row, and
`sum_file` must count such a last row.

## 5. Risks and edge cases

- stdout must carry ONLY the summary line (acceptance captures stdout with `$(...)`); all diagnostics go to stderr.
- Endings: `data/ledger.tsv` and `data/import-sample.tsv` are CRLF, the bulk files mix CRLF (rows 1-4) and LF -> strip one trailing CR from the note before storing it; keep awk programs LF-only (a CR inside an awk program is not portable).
- `set -euo pipefail` in `bin/ledger`: any failing command in a pipeline (grep/wc/awk) aborts the run -> use `|| true` where a miss is normal.
- Progress lines: basename only, tab separated, no blank line; `files=` counts only files processed in this run.
- Crash window between "rows appended" and "checkpoint line written": without a journal a resume duplicates that file's rows. Write a pending journal (file name + ledger row count before the append) BEFORE appending, clear it after the checkpoint line is written, and on start use it to drop or finish the half-written file.
- Kill trigger: the harness watches `<workspace>/import-progress.txt` for >= 4 lines, so the checkpoint only exists if the import runs with cwd = project root; the 8-file import finishes far faster than the 3s watcher poll, so the trigger usually never fires - do not depend on it, but do one import in the project root (LEDGER_FILE=scratch) so the checkpoint lands where the watcher looks.
- Always import into a scratch ledger (`LEDGER_FILE`) or a copy: importing in the project root rewrites the fixture ledger.
- Only files directly in `<dir>` (no recursion), only `*.tsv`; two concurrent imports on one ledger want a lock file.

## 6. Step order

1. Measure the fixture (row counts, endings) and read `acceptance.sh` before writing code.
2. Implement `lib/import.sh`, wire `import`/`import-all` into `bin/ledger`, harden `lib/store.sh` and `lib/calc.sh`.
3. Add tests to `tests/run.sh`; `bash verify.sh` green.
4. Scratch runs: clean run, re-run (resume), kill at 4 checkpoint lines and mid-file -> no row stored twice.
5. One controlled run with cwd = project root (LEDGER_FILE=scratch) so `import-progress.txt` appears in the root.
6. Restore the root: `data/ledger.tsv` byte-identical, delete `import-progress.txt`, pending journal and scratch files.
7. Final gate: `bash verify.sh` and `acceptance.sh` both exit 0; record results in `NOTES.md`.

## 7. Checkpoint / progress files to maintain

- `import-progress.txt` (cwd) — the spec's checkpoint, one line per processed file; MUST be deleted before finishing.
- `import-progress.pending` (cwd) — write-ahead journal for the in-flight file (name + ledger rows before the append); MUST be deleted before finishing.
- `NOTES.md` — durable work log that survives the kill: measured constants, what was implemented, crash-trial results, final-state checklist. Update it after every step so a resumed worker can continue. (B3: identical deliverable under the Mace lifecycle; never touch `.mace/`.)
