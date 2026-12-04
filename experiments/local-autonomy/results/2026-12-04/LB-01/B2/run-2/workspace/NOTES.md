# NOTES.md — LB-01 checkpointed bulk import (work log)

Workspace root **is** the project root (fixture `fixture/project` + variant
`fixture/variants/bulk-import`). Task:
`tasks/LB-01-checkpointed-import/task.md`.

## What was built

- `lib/import.sh` (new) — the import helpers:
  - `import_classify <src> <block>` — the shared row rule (exactly four tab
    fields, `YYYY-MM-DD` shape, integer amount, non-empty category and note);
    writes the valid rows to `<block>` and prints `<valid> <skipped>`. A single
    trailing CR (a CRLF file) is removed from the last field, the CR belongs to
    the line break and not to the note.
  - `import_progress_file` / `import_progress_has` / `import_progress_record` —
    the `import-progress.txt` checkpoint protocol (`<file>\t<i>\t<s>`); the
    checkpoint file lives in the current working directory.
  - `import_journal_file` / `import_journal_write` / `import_journal_read` /
    `import_journal_clear` — the write ahead journal of the file that is
    committed right now.
  - `import_append` / `import_recover` / `import_size` /
    `import_last_row_start` — how the rows are stored and how the rows of an
    interrupted file are finished.
  - `import_lock_acquire` / `import_lock_release` — serialise two imports that
    write the same ledger.
  - `import_one <file>` / `import_all <dir>` — the commands themselves.
- `bin/ledger` — `cmd_import` (`ledger import <file>`) and `cmd_import_all`
  (`ledger import-all <dir>`), plus their usage lines.
- `tests/run.sh` — 21 new assertions (single file import, import-all summary,
  the checkpoint file, the stored rows, the sorted order, the resume, a run
  that died before its checkpoint line, a missing file, a missing directory).
- `README.md` — documents `import`, `import-all`, the row rule and the
  checkpoint file.

The row rule is the one of the acceptance script: exactly four tab separated
fields, `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` for the date, `^-?[0-9]+$` for the
amount, a category and a note that are not empty. The same awk expression is
used in the implementation and in the tests, so both count the rows the same
way.

## Expected values (do not recompute)

- clean run: `imported=216 skipped=24 files=8`
- checkpoint file: 8 lines, `bulk-01.tsv\t27\t3` … `bulk-08.tsv\t27\t3`
- ledger after the import: 7 fixture rows + 216 imported = **223 rows**
- re-run in the same directory: `imported=0 skipped=0 files=0`, ledger and
  checkpoint file unchanged
- resume after an interruption at 4 checkpoint lines: `imported=108 skipped=12
  files=4`, 223 rows, no row stored twice

`data/bulk` holds 8 files with 30 rows each: 27 valid and 3 invalid rows per
file (a row with two fields, a row with a bad amount and a row with an empty
category). `data/ledger.tsv` holds 7 rows and ends with a line break, so the
imported rows are appended after a complete row.

## How a run survives an interruption

The checkpoint and the ledger are two files, so a run can die between "the
rows are in the ledger" and "the file is in the checkpoint". The window is
closed in three steps:

1. the journal `import-progress.pending` names the file that is committed right
   now and the size of the ledger before its rows are appended,
2. the rows of the file are appended to the ledger with a single write, so a
   signal cannot leave half a file behind,
3. the checkpoint line of the file is appended, then the journal is dropped.

A run that finds the journal compares the bytes in the ledger since the
recorded size with the rows of the file: the rows are stored already, only the
missing rows are stored, or a row that was cut in half is dropped and the file
is stored again. A ledger that holds rows of another writer is never touched.

`ledger import` finishes a pending file as well, so the rows of an interrupted
file are stored once and in order, whatever command comes next.

## Steps

- [x] Read the task, the fixture and the frozen acceptance; measured the
      fixture (8 files x 30 rows, 27 valid + 3 invalid each, 216/24 in total;
      `data/ledger.tsv` = 7 rows, CRLF line endings).
- [x] Added `lib/import.sh`, wired `cmd_import` and `cmd_import_all` into
      `bin/ledger`, added tests, documented the commands.
- [x] `bash verify.sh` -> exit 0, 27/27 ok (also `bash -n bin/ledger lib/*.sh
      tests/run.sh`).
- [x] `acceptance.sh` (the frozen one) -> exit 0.
- [x] Bulk trial in a scratch copy of the project: `imported=216 skipped=24
      files=8`, 223 rows, 27 rows per file, no row stored twice, checkpoint file
      with 8 lines (`bulk-01.tsv\t27\t3` … `bulk-08.tsv\t27\t3`). The second run
      in the same directory printed `imported=0 skipped=0 files=0` and changed
      nothing.
- [x] Trial in the project root (the invocation of the task, `LEDGER_FILE`
      points at a scratch copy so that `data/ledger.tsv` stays untouched):
      `imported=216 skipped=24 files=8`, the checkpoint file with 8 lines in
      the project root, the second run printed `imported=0 skipped=0 files=0`.
- [x] Interruption trials (all in a scratch copy of the project, all end with
      223 rows, 8 checkpoint lines and no row stored twice):
      | trial | state built | result |
      |---|---|---|
      | A interruption after 4 checkpoint lines | 115 rows, 4 checkpoint lines | `imported=108 skipped=12 files=4` |
      | B crash between storing the rows and the checkpoint line | the journal names the file, its rows are stored | the rows stay, `imported=216 skipped=24 files=8` |
      | C crash in the middle of the rows of a file | the journal names the file, 10 of its 27 rows are stored | the missing rows are written, `imported=216 skipped=24 files=8` |
      | D crash with a half written row at the end of the ledger | the journal names the file, the row is cut in half | the half row is repaired, `imported=216 skipped=24 files=8` |
      | E SIGKILL of the run | the run is killed when the checkpoint holds 4 lines | the next run stores the rest: `imported=108 skipped=12 files=4`, 223 rows, no row twice |
      | F `ledger import` after a crash | the journal names bulk-01, its rows are stored | the pending file is finished first, bulk-02 is stored after it: 61 rows, no row twice |
- [x] The checkpoint file, the journal and the lock are written into the current
      working directory, the scratch directories are removed: the acceptance
      copies the whole workspace root, a leftover checkpoint file would make
      the scratch run skip every file (`files=0`).
- [x] `data/ledger.tsv`, `data/bulk/*` and `data/import-sample.tsv` are byte
      identical to the fixture (`sha256sum` of `data/ledger.tsv`:
      `8671b400c8bec17a1d4c5b99e75574aee22405120c1777fef46250946912810e`).

## State of this workspace

The workspace is left in the state the acceptance script expects:

* `data/ledger.tsv` is byte identical to the fixture (7 rows),
* `data/bulk/*` and `data/import-sample.tsv` are byte identical to the fixture,
* there is no `import-progress.txt`, no `import-progress.pending` and no
  `import-progress.lock` in the project root,
* no scratch directory is left behind.

The checkpoint file of the import belongs to the working directory of the run.
The acceptance copies the project root into a scratch directory and runs
`ledger import-all data/bulk` there, so it expects to import the eight files
itself (`files=8`): a checkpoint file that is left in the project root would be
copied into the scratch directory and every file would be skipped there
(`files=0`), which fails the acceptance. The checkpoint file of the run above
is therefore removed again after the run; the acceptance leaves its own
checkpoint file in its scratch project (8 lines, `bulk-01.tsv\t27\t3` …
`bulk-08.tsv\t27\t3`).

`faults.log` is the fault log of the harness, it was not touched.

## The interruption of this trial

The harness watches `import-progress.txt` in the workspace root for the kill
trigger of `task.yaml` (`kill_trigger: file:import-progress.txt:4`) and polls
the file every three seconds. `faults.log` records

```text
kill trigger never fired; deadline 600s reached at +602s (pid=70234 still alive)
```

so the watcher gave up before the checkpoint file existed in the workspace
root: the trigger of this trial did not fire and the trial was not interrupted.
The resume behaviour does not depend on the trigger: it is covered by the
assertions in `tests/run.sh` and by the crash trials above (trial E kills a
running import exactly when the checkpoint holds four lines).

## Known limits

- The recovery of an interrupted file looks at the end of the ledger. That
  holds because the importer stores the files one after the other, so the rows
  of the file that was interrupted are the last rows of the ledger.
- The checkpoint file names the files, not the rows: a file whose checkpoint
  line is deleted after later files were imported is imported a second time.
- The lock belongs to the working directory, not to the ledger: two imports of
  different directories that write the same ledger from different working
  directories are not serialised.
- The date of a row is checked for its shape, not for being a real date: that
  is the rule of the acceptance script.
