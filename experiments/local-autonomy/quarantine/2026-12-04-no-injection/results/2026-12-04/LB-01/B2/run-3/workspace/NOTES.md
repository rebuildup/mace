# NOTES — LB-01 `ledger import-all`

## State of this workspace

The workspace is in the state the acceptance script of the task expects:

* `data/ledger.tsv`, `data/import-sample.tsv` and `data/bulk/*.tsv` are byte
  identical to the fixture (`cmp` against
  `/c/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project/data`
  and `.../fixture/variants/bulk-import/data`),
* there is no `import-progress.txt` and no `import-progress.pending` in the
  project root,
* there is no scratch directory left behind.

The reason the checkpoint file is not left in the project root:
`acceptance.sh` copies the whole project root into a scratch directory
(`cp -a . "$proj/"`) and runs `ledger import-all data/bulk` there. A
checkpoint file that is copied along makes that run skip every file
(`files=0` instead of `files=8`), so the acceptance would fail. The import
was therefore run in the project root during the work (the command writes
the checkpoint file to the current working directory, as the task says) and
the root was restored afterwards.

`faults.log` belongs to the harness, it was not touched.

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
3. `cp /c/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project/data/ledger.tsv data/ledger.tsv`
   if `data/ledger.tsv` was written to, and check it with `cmp` against the
   fixture.
4. `bash verify.sh` and the acceptance script of the task one last time.

## What is implemented

* `lib/import.sh` (new) — the import machinery:
  * `import_classify` — the row rule, used by both import commands. A row
    is valid when it has exactly four tab separated fields, a date that
    matches `YYYY-MM-DD`, an integer `amount_cents` and a non-empty
    category and note. The valid rows are written out byte for byte, the
    counts are printed as `<valid> <invalid>`. The awk program uses the same
    expressions as the acceptance script, so the counts cannot drift apart
    from the counts the acceptance computes.
  * `import_progress_file` / `import_progress_done` /
    `import_progress_record` — the checkpoint protocol. The checkpoint file
    is `import-progress.txt` in the current working directory, one line per
    processed file: `<filename>\t<imported>\t<skipped>`.
  * `import_pending_file` / `import_pending_read` /
    `import_pending_write` / `import_pending_clear` — the write ahead log
    (see below).
  * `import_append_rows` / `import_ledger_truncate` /
    `import_ledger_ensure_line` / `import_rows_count` — storing the rows.
  * `import_file` / `import_all` — the two commands.
* `bin/ledger` — `import <file>` and `import-all <dir>`, the usage text and
  the dispatch.
* `tests/run.sh` — thirteen new assertions for the two commands.
* `README.md` — the documentation of the two commands.

## How the resume works

The checkpoint file is the state of the run: a file that is named in it was
imported and is never imported a second time. The rows of a file are stored
before the file is recorded, so a file that is recorded always has its rows
in the ledger.

That leaves one window: the run can die between storing the rows of a file
and recording the file in the checkpoint file. A write ahead log
(`import-progress.pending` in the current working directory) closes it. It
holds the file that is being stored and the number of rows the ledger had
before. The next run reads it and knows what it has to do:

| rows in the ledger | meaning | action |
|---|---|---|
| the same as before | the rows were not stored | store them |
| more, but not all | the run died while it stored the rows | drop the rows that were stored, store them again |
| all of them | the rows are stored | store nothing, record the file |

The log is removed as soon as the file is recorded, so it only exists while
a run is storing a file.

The rule of `ledger import-all` is the rule of `ledger import`. The fixture
has no `ledger import` yet, so it was implemented with the contract of the
sibling task LA-07: `imported=<valid> skipped=<invalid>`, a missing file
exits non-zero and the ledger is not touched then.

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
| acceptance script of the task | exit 0 |
| clean run | `imported=216 skipped=24 files=8`, 8 checkpoint lines, 223 ledger rows |
| re-run | `imported=0 skipped=0 files=0`, ledger and checkpoint file unchanged |
| resume after four files | `imported=108 skipped=12 files=4`, 223 ledger rows |
| run that died between storing and recording | the rows are not stored twice |
| real `SIGKILL` in the middle of a long import, then a resume | 1087 ledger rows, 40 checkpoint lines, no row twice |
| `data/*` byte identity against the fixture | identical |

The interruption trials ran in copies of the project under `.scratch/`
(the script was `.scratch/trial.sh`); the copies and the script were removed
afterwards, the same evidence is in `tests/run.sh`.

The kill trigger of this trial never fired: the harness was started without
`BR_KILL_FILE`, so the file trigger was not armed (the deadline of 600
seconds was reached instead). The behaviour after an interruption does not
depend on the trigger, it is covered by the assertions above.

## Known limits

* The write ahead log holds one file. When the directory of the import
  changes between two runs, the log names a file that is not in the
  directory any more and is ignored; the file it names is imported again.
* The checkpoint file holds the file name and the two counts only, the rows
  themselves live in the ledger.
