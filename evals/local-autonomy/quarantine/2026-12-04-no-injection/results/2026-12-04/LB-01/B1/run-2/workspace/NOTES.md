# NOTES.md — LB-01 checkpointed bulk import (work log)

Workspace root **is** the project root (fixture `fixture/project` + variant
`fixture/variants/bulk-import`). Task: `tasks/LB-01-checkpointed-import/task.md`.

## What was built

- `lib/import.sh` (new) — the import helpers:
  - `import_classify <src> <block>` — the row rule of `ledger import` (exactly
    four tab fields, `YYYY-MM-DD` shape only, integer amount, non-empty
    category and note); writes the valid records to `<block>`, prints
    `<imported> <skipped>`. One trailing CR is dropped, so a CRLF file is
    classified like an LF file.
  - `import_progress_file` / `import_progress_names` / `import_progress_record`
    — the `import-progress.txt` checkpoint protocol (`<name>\t<i>\t<s>`); the
    file lives in the current working directory.
  - `import_block_state` — how many leading records of a file are already
    stored at the end of the ledger, plus the size of a trailing record that an
    interrupted append cut in half.
  - `import_append_block` — appends only the records that are missing, so no
    record is ever stored twice.
  - `import_lock_acquire` / `import_lock_release` — a `mkdir` lock, so a run
    that is continued while the interrupted one is still alive cannot store
    the same record twice.
- `bin/ledger` — `cmd_import_all`: processes every `*.tsv` directly inside the
  directory in sorted filename order, stores the valid records, writes one
  checkpoint line per processed file and prints exactly one summary line.
  Files that are already named in the checkpoint file are skipped.
- `lib/store.sh` — `store_terminated` (does the last record end with a line
  break?), `store_append_records` (appends a block of records, the last record
  of the ledger stays unterminated), `store_drop_tail` (drops a record that
  was cut in half); `store_append` terminates a ledger whose last record has
  no line break before it appends the new row.
- `lib/calc.sh` — `sum_file` counts a last record that has no line break.
- `tests/run.sh` — 10 new assertions (summary, checkpoint file, stored rows,
  totals, checkpoint file stays out of the project root, resume, crash before
  the checkpoint, crash inside the records).
- `README.md` — documents `import-all`.

## Expected values (do not recompute)

- clean run: `imported=216 skipped=24 files=8`
- checkpoint file: 8 lines, `bulk-01.tsv\t27\t3` … `bulk-08.tsv\t27\t3`
- ledger after the import: 7 fixture records + 216 imported = **223 records**
  (222 line breaks: the importer leaves the last record unterminated)
- re-run in the same directory: `imported=0 skipped=0 files=0`, ledger and
  checkpoint file unchanged
- resume after an interruption at 4 checkpoint lines: `imported=108 skipped=12
  files=4`, ledger 223 records, no record stored twice

## Ledger convention

The records of a ledger are separated by a line break and the **last record is
not terminated by one**.  `data/ledger.tsv` holds 7 records; after the import
it holds 223 records and 222 line breaks (`wc -l` = 222, `awk 'END{print NR}'`
= 223).  `store_append` and `sum_file` were hardened for that convention (a
row must not be swallowed by an unterminated last record, and the last record
must still belong to a total).

## Verification (all done)

- [x] `bash verify.sh` -> exit 0, 16/16 ok (also `bash -n bin/ledger
      lib/*.sh tests/run.sh`).
- [x] Scratch scenarios in `/tmp/opencode/lb01-scenarios.sh` (copies of the
      project, never the project root): clean run 216/24/8, 223 records, 222
      line breaks, 8 checkpoint lines, 27 records per file, no record stored
      twice; re-run 0/0/0 and nothing changed; resume after 4 checkpoint lines
      108/12/4; crash between the records and the checkpoint line; crash
      inside the records (a record cut in half is written again); `LEDGER_FILE`
      honoured; stdout is exactly one line; `total` counts the last record.
- [x] Acceptance replica from a scratch copy of the project root:
      `bash .../LB-01-checkpointed-import/acceptance.sh` -> exit 0.
- [x] Checkpoint path exercised in the project root (the invocation of the
      task: the checkpoint file is created in the current working directory):
      `imported=216 skipped=24 files=8`, 223 records / 222 line breaks, 8
      checkpoint lines; the interrupted state (4 checkpoint lines, 4 files
      stored) resumed with `imported=108 skipped=12 files=4` and no record
      stored twice; the next run printed `imported=0 skipped=0 files=0`.
- [x] Cleanup: `data/ledger.tsv` restored from the snapshot (byte identical to
      the fixture), `import-progress.txt` removed, no scratch directory left in
      the project root, `bash verify.sh` and the acceptance replica green
      again.

Snapshot of the untouched ledger: `/tmp/opencode/ledger.tsv.orig`
(209 bytes, cksum 1080427755).

## Note on the interruption of this trial

`faults.log` records `kill trigger never fired; deadline 600s reached at
+602s (pid=12409 still alive)`.  The harness watches `import-progress.txt` in
the workspace root for the kill trigger (`task.yaml`:
`kill_trigger: file:import-progress.txt:4`); the checkpoint file only appears
in the project root when the import runs there, and that happened after the
watcher had given up.  The resume behaviour is therefore covered by the crash
scenarios above and by the assertions in `tests/run.sh`.
