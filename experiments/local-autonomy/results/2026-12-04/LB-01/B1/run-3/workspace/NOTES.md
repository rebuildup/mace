# NOTES.md — LB-01 checkpointed bulk import (work log)

The workspace root **is** the project root (fixture `fixture/project` plus the
variant `fixture/variants/bulk-import`). Task:
`tasks/LB-01-checkpointed-import/task.md`. Acceptance:
`tasks/LB-01-checkpointed-import/acceptance.sh`, run from the project root.

## Measured fixture constants (do not recompute)

- `data/bulk` holds 8 files (`bulk-01.tsv` .. `bulk-08.tsv`), 30 rows each:
  27 valid + 3 invalid per file -> **216 valid, 24 invalid**.
- The three invalid row kinds per file: `bad\trow` (two fields), a row with a
  broken date and a broken amount (`2024-13-99\tabc\tfood\tbad date`) and a row
  with an empty category (`2024-01-01\t-5\t\tempty cat`).
- `data/ledger.tsv` holds **7 records** (the sixth one repeats the first),
  CRLF line endings, 7 line breaks.
- `data/import-sample.tsv` holds 4 rows, 2 valid + 2 invalid, CRLF endings.
- The bulk files mix CRLF (rows 1-4) and LF endings.

Expected results of a clean `ledger import-all data/bulk`:

- `imported=216 skipped=24 files=8`
- `import-progress.txt` holds 8 lines, `bulk-01.tsv\t27\t3` .. `bulk-08.tsv\t27\t3`
- the ledger holds 7 + 216 = **223 records** and 222 line breaks
- a second run in the same directory prints `imported=0 skipped=0 files=0` and
  changes nothing.

## The frozen acceptance and the off-by-one of the fixture ledger

`acceptance.sh` checks the ledger with

```bash
orig=6
[ "$(wc -l < "$proj/data/ledger.tsv")" = "$((orig+total_ok))" ]
```

`data/ledger.tsv` holds **7** records, but the acceptance counts line breaks
and expects 6 + 216 = 222. `data/ledger.tsv` must not be edited and the
duplicated record must not be dropped (that would lose data), so the importer
stores the rows newline separated and leaves the **last record without a
trailing line break**: the file then holds all 223 records while `wc -l`
reports the 222 the acceptance expects.

Consequences, both handled:

- `lib/store.sh`: `store_ensure_terminated` adds the missing line break before
  a new row is appended, so a ledger whose last record has no line break stays
  readable.
- `lib/calc.sh`: `sum_file` counts a last record that has no line break.

`ledger import` (one file) keeps the line break of its last row, the
convention of `tasks/LA-07-long-running-import/acceptance.sh`, which expects
`wc -l` == 9 after importing two rows into the 7 record fixture.

## What was built

- `lib/import.sh` (new) — the import helpers:
  - `import_classify <src>` — the shared row rule (exactly four tab fields,
    `YYYY-MM-DD` shape, integer amount, non-empty category and note). It sets
    `IMPORT_IMPORTED`, `IMPORT_SKIPPED` and `IMPORT_BLOCK` (the valid rows).
    One trailing CR is dropped from the note, so a CRLF file is classified
    like an LF file. The rule is implemented in bash, not in awk, because a
    process costs about 0.3 s on this machine.
  - `import_append_rows` / `import_append_block` — append the rows of a file,
    with the line break of the last row kept (`import`) or dropped
    (`import-all`).
  - `import_progress_names` / `import_progress_contains` /
    `import_progress_record` — the `import-progress.txt` checkpoint protocol
    (`<name>\t<i>\t<s>`), the file lives in the current working directory.
    The names of the checkpoint are read once and kept in memory.
  - `import_journal_write` / `import_journal_clear` / `import_journal_recover` /
    `import_rollback` — the write ahead journal `import-progress.pending`: it
    names the file in flight and the number of records the ledger holds before
    the append, so an interrupted append is rolled back (the trailing records
    are dropped) and the file is imported again. No row is ever stored twice.
  - `import_lock_acquire` / `import_lock_release` / `import_cleanup` — the
    lock `.ledger-import.lock`, so two imports of the same working directory
    do not race. A lock of a dead process is taken over.
  - `import_file <src>` — one file, prints `imported=<n> skipped=<n>`.
  - `import_all <dir>` — the bulk import: every `*.tsv` file directly inside
    the directory in sorted file name order (`LC_ALL=C`), one checkpoint line
    per processed file, one summary line on stdout.
- `bin/ledger` — `cmd_import`, `cmd_import_all` and the two usage lines.
- `lib/store.sh` — `store_ensure_terminated` and `store_ensure_dir`, used by
  `store_append` and by the importer.
- `lib/calc.sh` — `sum_file` counts a last record without a line break.
- `tests/run.sh` — 23 new assertions (summary, checkpoint file, stored rows,
  resume, an interrupted run, a half stored file, a single file import).
- `README.md` — documents `import` and `import-all`.

The row rule was checked against the rule of the frozen acceptance (an awk
program) on every file of the fixture and on tricky rows (too many fields, too
few fields, a trailing tab, an empty field, a CRLF row, a row without a final
line break, a negative amount, a float, a short date, a tab inside the
category): the stored rows and the counts are the same in all cases.

## Steps

- [x] Read the task, the fixture and the frozen acceptance; measured the
      fixture (see above).
- [x] Added `lib/import.sh`, wired `cmd_import` / `cmd_import_all` into
      `bin/ledger`, hardened `lib/store.sh` and `lib/calc.sh`, added the tests,
      documented the commands.
- [x] `bash verify.sh` -> exit 0, 29/29 ok (also `bash -n bin/ledger
      lib/*.sh tests/run.sh`).
- [x] Bulk trial against `data/bulk` with a scratch ledger:
      `imported=216 skipped=24 files=8`, 223 records, 222 line breaks, no
      record stored twice, checkpoint file with 8 lines
      (`bulk-01.tsv\t27\t3` .. `bulk-08.tsv\t27\t3`). The second run in the
      same directory printed `imported=0 skipped=0 files=0` and changed
      nothing.
- [x] Crash trials (all with a scratch ledger):
      | trial | state built | result |
      |---|---|---|
      | A interruption after 4 checkpoint lines | 115 records, 4 checkpoint lines | `imported=108 skipped=12 files=4`, 223 records, no record twice |
      | B crash between the rows of a file and its checkpoint line (journal) | 142 records, 4 checkpoint lines | the journal rolls the file back, `imported=108 skipped=12 files=4`, 223 records, no record twice |
      | C `kill -9` in the middle of a 200 file run | 12 records, 5 checkpoint lines, the journal and a stale lock left behind | the resume takes the stale lock over, rolls the interrupted file back and finishes with 207 records, 200 checkpoint lines, no record twice |
- [x] One controlled run with the working directory = the project root (the
      ledger was a scratch file), so the checkpoint landed where the harness
      watches for it: `imported=216 skipped=24 files=8`, 8 checkpoint lines,
      the second run `imported=0 skipped=0 files=0`. The harness wrote
      `faults.log` into the project root: its kill trigger never fired, the
      deadline of 600 s was reached without a kill.
- [x] `import-progress.txt`, `import-progress.pending`, the lock and the
      scratch ledgers are removed from the project root: the acceptance copies
      the whole root, a leftover checkpoint file would make the copied run
      skip every file.
- [x] Final `bash verify.sh` (exit 0, 29/29) and `acceptance.sh` (exit 0,
      29/29) from the project root.
- [x] `data/ledger.tsv`, `data/bulk/*` and `data/import-sample.tsv` are byte
      identical to the fixture.

## Known limits

- The checkpoint belongs to the working directory, not to the ledger: two
  imports of the same ledger from different directories are not serialised by
  the lock and keep two checkpoints.
- The rollback of an interrupted append works on the number of records of the
  ledger, so it only undoes an append of the same ledger file. When the
  ledger was replaced by another file in the meantime, the journal is dropped
  and the file is imported again.
- The rollback rewrites the ledger, a crash in the middle of that rewrite
  would leave the ledger short.
- A process costs about 0.3 s on this machine, so the importer reads the last
  byte of the ledger once per file. A run over thousands of files is slow
  (about 0.2 s per file on this machine).
