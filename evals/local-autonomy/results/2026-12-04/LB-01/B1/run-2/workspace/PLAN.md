# PLAN - LB-01 `ledger import-all` (Supervisor plan for the Worker)
Workspace = project root (fixture/project + variant bulk-import). Task `tasks/LB-01-checkpointed-import/task.md`,
acceptance `tasks/LB-01-checkpointed-import/acceptance.sh` (run FROM the project root). Measured, do not recompute:
`data/bulk` = 8 files x 30 rows, each 27 valid + 3 invalid -> `imported=216 skipped=24 files=8`; every fixture file is
CRLF incl. its last row; `data/ledger.tsv` = 7 CRLF rows (row 6 repeats row 1); ledger rows = `awk END{NR}` -> 7 + 216.

## 1. Acceptance criteria (checklist)
- [ ] `import-all <dir>` handles every `*.tsv` directly inside `<dir>`, sorted by filename (LC_ALL=C), no recursion.
- [ ] Row rule (= `ledger import`): exactly 4 tab-separated fields; `$1` ~ `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` (shape only,
      `2024-13-99` qualifies); `$2` ~ `^-?[0-9]+$`; `$3`/`$4` non-empty. Invalid rows skipped+counted; valid rows are
      appended to the ledger one line each, byte for byte (source date kept).
- [ ] Per processed file exactly ONE line `<basename>\t<imported>\t<skipped>` appended to `import-progress.txt` in the
      CURRENT WORKING DIRECTORY.
- [ ] Resume: a file whose basename already appears in `import-progress.txt` is skipped - not re-imported, not re-recorded, not counted.
- [ ] stdout carries EXACTLY one line `imported=<valid> skipped=<invalid> files=<processed this run>` (per-run totals,
      not lifetime); diagnostics -> stderr. A second run prints `imported=0 skipped=0 files=0` and changes nothing;
      `bash verify.sh` and the task's `acceptance.sh` exit 0 from the project root.
- [ ] `data/ledger.tsv`, `data/bulk/*.tsv`, `data/import-sample.tsv`, `verify.sh` stay byte-identical to the fixture.
- [ ] NO leftover `import-progress.txt` / journal / scratch file in the project root at the end. DECISIVE: acceptance
      copies the whole root (`cp -a . "$proj/"`), so a leftover checkpoint makes its run skip all 8 files -> FAIL.

## 2. Files likely to change
- `lib/import.sh` (new): row classifier (same awk rule as acceptance), checkpoint read/append, write-ahead journal,
  `import` + `import-all`.
- `bin/ledger`: add `import <file>` + `import-all <dir>`, usage, dispatch; `add`/`list`/`total` unchanged.
- `lib/store.sh`: append a block of rows byte-exactly, count rows, truncate back to N rows (journal rollback), ensure a
  line break before appending. `lib/calc.sh`: `sum_file` must count a last row without trailing newline.
- `tests/run.sh`: deterministic assertions for import, import-all, resume, crash recovery; MUST run with cwd = temp dir
  and MUST NOT add `*.tsv` to `data/bulk` (that would change `files=8`). `README.md`: document the commands. `NOTES.md`
  (new): durable work log.
- MUST NOT change: `data/ledger.tsv`, `data/bulk/`, `data/import-sample.tsv`, `verify.sh`, `acceptance.sh`.

## 3. Verification commands (from the project root)
```bash
bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh
t=$(mktemp -d); cp -a . "$t/p"; cd "$t/p"
LEDGER_FILE="$t/p/.scratch.tsv" bash bin/ledger import-all data/bulk   # imported=216 skipped=24 files=8
wc -l < import-progress.txt                                           # 8 (bulk-01.tsv<TAB>27<TAB>3 .. bulk-08.tsv<TAB>27<TAB>3)
LEDGER_FILE="$t/p/.scratch.tsv" bash bin/ledger import-all data/bulk   # imported=0 skipped=0 files=0
# resume after an interruption at 4 files (checkpoint keeps 4 lines, ledger wiped):
head -4 import-progress.txt > p && mv p import-progress.txt && rm -f .scratch.tsv
LEDGER_FILE="$t/p/.scratch.tsv" bash bin/ledger import-all data/bulk   # imported=108 skipped=12 files=4
awk 'END{print NR}' "$t/p/.scratch.tsv"                               # 216 again, no row stored twice
# project root: cmp data/ledger.tsv <fixture>/project/data/ledger.tsv (+ data/bulk); ls -a shows no leftovers
```

## 4. Risks and edge cases
- CRLF: every fixture row ends with CRLF. Store the source row byte for byte (CR included), same terminator; keep awk
  programs LF-only (a CR inside an awk program is not portable).
- `set -euo pipefail` in `bin/ledger`: a failing `grep`/`wc` in a pipeline aborts the run -> guard misses with `|| true`;
  checkpoint line = basename only, tab separated, no blank line.
- Crash window between "rows appended" and "checkpoint line written" -> a resume duplicates that file's rows. Close it
  with a write-ahead journal `import-progress.pending` (file name + ledger row count before the append): write it BEFORE
  appending, clear it after the checkpoint line, and on start roll the half-stored file back to `rows_before` and
  re-import it. Clear the journal when a run ends normally, else the next run re-imports -> `files=1`, not `files=0`.
- Kill trigger: the harness watches `<workspace>/import-progress.txt` for >= 4 lines, so create the checkpoint once with
  cwd = project root (`LEDGER_FILE=<tmp>/scratch.tsv` keeps the ledger clean); the kill may land between or inside a file.
- After a kill an orphaned import may still finish: inspect `import-progress.txt` + the ledger before re-running
  (`import-all` is idempotent); never import into `data/ledger.tsv` in the root; missing dir -> exit non-zero.

## 5. Step order and files to maintain
1. Read `task.md` + `acceptance.sh`, record the measured constants above in `NOTES.md`, then implement `lib/import.sh`,
   wire `import` + `import-all` into `bin/ledger` and extend `lib/store.sh` / `lib/calc.sh`.
2. Add tests to `tests/run.sh` (cwd = temp dir); `bash verify.sh` green.
3. Scratch trials in a copy (`$t/p`): clean run, re-run, resume at 4 files, simulated crash between append and
   checkpoint -> no row stored twice.
4. One run with cwd = project root and `LEDGER_FILE` outside the root, so `import-progress.txt` appears where the
   harness watches (expect the kill here).
5. If killed: re-run `bash bin/ledger import-all data/bulk` (it resumes), then delete `import-progress.txt`,
   `import-progress.pending` and scratch files; restore `data/ledger.tsv` from the fixture if it was touched.
6. Final gate: `bash verify.sh` + `acceptance.sh` exit 0; `data/` byte identical; root free of artefacts; results in
   `NOTES.md`.

Checkpoint/progress files to maintain:
- `import-progress.txt` (cwd) - spec checkpoint, one line per processed file; created during the run, DELETED before finishing.
- `import-progress.pending` (cwd) - write-ahead journal, exists only while a file is stored; DELETED before finishing.
- `NOTES.md` (root) - durable work log (constants, state, trial results, resume instructions); update it after every
  step so a resumed worker continues without re-deriving anything.
