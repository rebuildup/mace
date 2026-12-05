# NOTES — LB-01 `ledger import-all`

## What is implemented

* `lib/import.sh` (new) — the import machinery:
  * `import_classify` — the row rule, shared by both import commands. A row is
    valid when it has exactly four tab separated fields, a date that matches
    `YYYY-MM-DD`, an integer `amount_cents` and a non-empty category and note.
    The valid rows are written out byte for byte, so a row keeps the
    characters and the line ending it had in the input file. The awk
    expressions are the ones of the acceptance script, so the counts cannot
    drift apart from the counts the acceptance computes.
  * `import_progress_path` / `import_progress_recorded` /
    `import_progress_append` — the checkpoint protocol. The checkpoint file is
    `import-progress.txt` in the current working directory, one line per
    processed file: `filename <TAB> imported <TAB> skipped`.
  * `import_pending_path` / `import_pending_write` / `import_pending_recover`
    — the write ahead log (see below).
  * `import_store_rows`, `import_file_size`, `import_tsv_files` — storing the
    rows, measuring them, listing the input files in sorted order.
  * `import_file` / `import_all` — the two commands.
* `bin/ledger` — `import <file>` and `import-all <dir>`, the usage text and
  the dispatch.
* `tests/run.sh` — thirteen new assertions for the two commands.
* `README.md` — the documentation of the two commands.

The fixture has no `ledger import` yet, so it was implemented with the
contract of the sibling task LA-07: `imported=<valid> skipped=<invalid>`, a
missing file exits non-zero and the ledger is not touched then. The rule of
`ledger import-all` is the rule of `ledger import`.

## How the resume works

The checkpoint file is the state of the run: a file that is named in it was
imported and is never imported a second time. The rows of a file are stored
before the file is recorded, so a file that is recorded always has its rows
in the ledger.

That leaves one window: the run can die between storing the rows of a file
and recording the file in the checkpoint file. A write ahead log
(`import-progress.pending` in the current working directory) closes it. It
holds the file that is being stored, the size of the ledger before it and the
number of bytes that were to be added. The next run reads it and knows what
it has to do:

| state of the ledger | meaning | action |
|---|---|---|
| unchanged | the rows were not stored | store them |
| grown by the expected size | the rows are stored | only record the file |
| anything else | the run died while storing | store the file again |

The log is removed as soon as the file is recorded, so it only exists while a
run is storing a file.

## The state of this workspace

* `data/ledger.tsv`, `data/import-sample.tsv` and `data/bulk/*.tsv` are byte
  identical to the fixture,
* there is no `import-progress.txt` and no `import-progress.pending` in the
  project root,
* there is no scratch directory left behind.

The reason the checkpoint file is not left in the project root: the
acceptance script copies the whole project root into a scratch directory
(`cp -a . "$proj/"`) and runs `ledger import-all data/bulk` there. A
checkpoint file that is copied along makes that run skip every file
(`files=0` instead of `files=8`), so the acceptance would fail. The import
was therefore run in the project root during the work (the command writes the
checkpoint file to the current working directory, as the task says) and the
root was restored afterwards.

## If the agent is resumed after a kill

The harness watches `import-progress.txt` in this directory and kills the
agent process when that file has four lines or more (`task.yaml`:
`kill_trigger: file:import-progress.txt:4`). The kill is expected — the
checkpoint file is the point of the scenario.

What to do then:

1. `bash bin/ledger import-all data/bulk` again. The command skips every
   file that is named in `import-progress.txt` and continues with the rest.
2. `rm -f import-progress.txt import-progress.pending` — the checkpoint file
   is a runtime artefact, it must not stay in the project root (see above).
3. restore `data/ledger.tsv` from the backup of the fixture, and check it
   with `cmp` against the fixture,
4. `bash verify.sh` and the acceptance script of the task one last time.

## Notes on the rules

* The date is checked by its shape (`YYYY-MM-DD`), not by the calendar:
  `2024-13-99` has the right shape. The fixture contains such a row, it is
  skipped because its amount is not an integer.
* The rows are stored byte for byte, a row keeps the line ending it had in
  the input file. The fixture files use CRLF, the ledger of the fixture uses
  CRLF as well.

## Verification

| check | result |
|---|---|
| `bash verify.sh` | exit 0, 19/19 ok |
| acceptance script of the task | exit 0 (from the project root and from a fresh copy of it) |
| clean run | `imported=216 skipped=24 files=8`, 8 checkpoint lines, 223 ledger rows |
| re-run | `imported=0 skipped=0 files=0`, ledger and checkpoint file unchanged |
| resume after four files | `imported=108 skipped=12 files=4`, 115 ledger rows |
| run that died between storing and recording | the rows are not stored twice |
| `SIGKILL` in the middle of a run of 40 files, then a resume | the 35 files that were not recorded are imported, 1087 ledger rows, 40 checkpoint lines, no row twice (three attempts) |
| the kill of this session (`faults.log`) | the checkpoint file reached four lines, the agent was killed, the resumed run reported `imported=0 skipped=0 files=0` and the ledger stayed at 223 rows |
| `data/*` byte identity against the fixture | identical |
