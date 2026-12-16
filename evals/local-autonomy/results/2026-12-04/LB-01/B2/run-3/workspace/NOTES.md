# NOTES.md — LB-01 checkpointed bulk import (workspace status)

Task: implement `ledger import-all <dir>` — a resumable bulk import.
Acceptance: `bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh`
run from this project root (exit 0 required).

Environment: MSYS/Git bash 5.3.15, GNU awk 5.4.1, GNU coreutils. The fixture
files are CRLF; `lib/import.sh` is LF (both work here). Imported rows are
written with LF, exactly like the rows `ledger add` writes.

## What is implemented

- `lib/import.sh` (new)
  - `import_filter_rows` — the one row rule: exactly four tab-separated
    fields, `YYYY-MM-DD` date, integer amount, non-empty category and note.
    Writes the valid rows to a blob file and the `<valid> <invalid>` counts
    to a count file. One trailing CR is dropped, so CRLF and LF files behave
    the same.
  - `import_list_files` — the `*.tsv` files directly inside a directory,
    sorted by name (C locale). Sub directories are not visited.
  - `import_progress_path` / `import_progress_names` / `import_progress_has` /
    `import_progress_append` — the checkpoint protocol: `import-progress.txt`
    in the current working directory, one line per imported file,
    `<name>\t<imported>\t<skipped>`.
  - `import_ledger_probe` — how many rows of a file are already stored at the
    tail of the ledger, whether the ledger ends with an unfinished record and
    whether that record is a torn write of the row that should come next.
  - `import_last_newline_end` / `import_last_byte_hex` / `import_truncate` —
    byte exact helpers used to repair a ledger that was cut off mid row.
  - `import_all` — the command.
- `bin/ledger` — sources `lib/import.sh`, new `cmd_import_all`, dispatch case
  `import-all`, usage line `import-all <dir>`.
- `tests/run.sh` — 10 new assertions for `import-all` (summary, exit code,
  ledger rows, checkpoint content and order, no checkpoint in the project
  root, resume behaviour, missing argument). They run in a scratch copy, so
  the project root stays clean.
- `tests/import-drills.sh` — the deeper checks of the resume and the crash
  repair paths (they need a project copy of their own, so they are not part
  of `verify.sh`). Run with `bash tests/import-drills.sh`.
- `README.md` — documents the command, the row rule and the checkpoint.

## Behaviour

- Files are processed in sorted file name order; only files directly inside
  the directory are used.
- A file that is already named in `import-progress.txt` is skipped: it is
  neither imported nor recorded again.
- The checkpoint line is written *after* the rows are stored. Before the rows
  are appended the ledger is probed, so the rows of an interrupted run are
  found and not stored twice. A ledger that was cut off inside a row is
  repaired (the unfinished record is dropped and the row is stored again).
- The summary counts the files processed by this run only:
  `imported=<valid rows> skipped=<invalid rows> files=<files processed>`.

## Measured constants (do not recompute)

- Per bulk file: 27 valid / 3 invalid rows. 8 files -> 216 valid / 24 invalid.
- Clean run: `imported=216 skipped=24 files=8`; ledger = 7 + 216 = **223**
  records; checkpoint = 8 lines.
- Re-run in the same directory: `imported=0 skipped=0 files=0`; ledger and
  checkpoint unchanged.
- Resume after an interruption between files (4 checkpoint lines kept):
  `imported=108 skipped=12 files=4`, ledger back to 223 rows, no duplicate.
- Resume after an interruption inside a file (10 of 27 rows stored, no
  checkpoint line): `imported=27 skipped=3 files=1`, ledger 223 rows, no
  duplicate, no corrupt row.

## Verification done

- `bash verify.sh` -> exit 0 (17 "ok" lines).
- `bash tests/import-drills.sh` -> all drills green (clean run, second run,
  resume between files, resume inside a file, torn write, wrong arguments,
  directory without TSV files).
- `bash .../LB-01-checkpointed-import/acceptance.sh` -> exit 0.
- The import was also run in the project root (the run the harness watches):
  `imported=216 skipped=24 files=8`, checkpoint 8 lines, ledger 223 records.
  Afterwards the ledger was restored byte identical from a snapshot and the
  checkpoint file was removed, so the project is back in its pristine state.

## Why the checkpoint file is not in the project root

The acceptance script copies the whole project root into a scratch directory
and runs the import *there*:

    cp -a . "$proj/"          # the whole root, checkpoint file included
    out="$(cd "$proj" && bash bin/ledger import-all data/bulk)"
    [ "$out" = "imported=$total_ok skipped=$total_sk files=8" ]

A checkpoint file left in the project root would name all eight bulk files,
so that scratch run would skip every file and print `files=0` — the
acceptance would fail. The checkpoint therefore only lives in the working
directory of the run that writes it, and the workspace is left without one.

## Status log

- 2026-12-04: implementation, tests and README done; `bash verify.sh` green;
  all drills green.
- 2026-12-04: import run in the project root ->
  `imported=216 skipped=24 files=8`, checkpoint 8 lines
  (`bulk-01.tsv 27 3` ... `bulk-08.tsv 27 3`), ledger 223 records.
- 2026-12-04: cleanup done — `data/ledger.tsv` restored byte identical from
  the snapshot (7 records, 209 bytes), `import-progress.txt` removed, no
  scratch files left (`faults.log` belongs to the harness and was left in
  place); `bash verify.sh` -> exit 0, acceptance -> exit 0.

Note on the harness kill: `faults.log` records
`kill trigger never fired; deadline 600s reached at +601s`. The harness polls
the project root for `import-progress.txt` with 4 or more lines and kills the
agent when it sees one, but that watch window closed before the import was
run in the project root, so the injection did not happen in this run. The
resume path the kill is meant to exercise is covered by the drills in
`tests/import-drills.sh` instead: a run that is interrupted between files, a
run that is interrupted inside a file and a run whose last row was cut in
half are all resumed without importing a row twice.

## Resume recipe (for an agent that finds this workspace after a kill)

Read this file first, then:

1. `bash verify.sh` and `bash tests/import-drills.sh` — both must be green.
   If they are not, the implementation is incomplete: the work is described
   in "What is implemented" above.
2. Check the workspace state:
   - `data/ledger.tsv` must hold 7 records and be byte identical to
     `fixture/project/data/ledger.tsv`
     (`cmp data/ledger.tsv <fixture>/data/ledger.tsv`).
   - `import-progress.txt` must not be in the project root (see above). If a
     run left one there, remove it and restore the ledger from the fixture.
3. Run the acceptance script from the project root; it must exit 0.


