# NOTES — LB-01 `ledger import-all`

Resumed bearer of marker `d54aecee-6337-41a1-b0b6-3cf32c65eb28` (the first
bearer was killed by the harness before it changed anything: the workspace held
the untouched fixture, no checkpoint file, no journal and no code change).

## What is implemented

* `lib/import.sh` (new) — the import machinery:
  * `import_classify` — the row rule, shared by both import commands. A row is
    valid when it has exactly four tab-separated fields, the date matches
    `YYYY-MM-DD`, `amount_cents` is an integer and `category` and `note` are
    not empty. Valid rows are written out byte for byte, the counts are
    reported as `<valid> <invalid>`. The awk program uses the same expressions
    as the frozen `acceptance.sh`, so the counts cannot drift apart from the
    counts the acceptance computes.
  * `import_progress_names` / `import_progress_record` — the checkpoint
    protocol. The checkpoint file is `import-progress.txt` in the current
    working directory, one line per processed file:
    `<filename><TAB><imported><TAB><skipped>`.
  * `import_pending_write` / `import_pending_read` / `import_pending_clear` /
    `import_recover_pending` — the write ahead journal (see below).
  * `import_file` / `import_all` — the two commands.
* `lib/store.sh` — `store_rows_count`, `store_ensure_trailing_newline`,
  `store_append_rows` and `store_truncate_rows` (the ledger helpers the
  import needs: byte exact appends and the rollback of a half stored file).
* `bin/ledger` — the commands `import <file>` and `import-all <dir>`, the usage
  text and the dispatch.
* `tests/run.sh` — eighteen new assertions for the two commands.
* `README.md` — the documentation of the two commands.

`ledger import <file>` follows the contract of the sibling task LA-07
(`imported=<valid> skipped=<invalid>`, a file that cannot be read exits
non-zero and leaves the ledger alone). The fixture had no `ledger import` yet,
the rules of `import-all` are identical to it.

## How the resume works

The checkpoint file is the state of the run: a file that is named in it was
imported and is never imported a second time. The rows of a file are stored
before the file is recorded, so a file that is recorded always has its rows in
the ledger.

That leaves one window: the run can die between storing the rows of a file and
recording the file in the checkpoint file. A write ahead journal
(`import-progress.pending` in the current working directory) closes it. It
holds the file that is being stored and the number of rows the ledger had
before. The next run reads it and knows what it has to do:

| rows in the ledger | meaning | action |
|---|---|---|
| the same as before | the rows were not stored | store them |
| more, but not all | the run died while it stored the rows | drop the rows that were stored, store them again |
| all of them | the rows are stored | store nothing, record the file |

The journal is removed as soon as the file is recorded, so it only exists while
a run is storing a file.

## The state of this workspace

The workspace is in the state the acceptance script of the task expects:

* `data/ledger.tsv`, `data/import-sample.tsv` and `data/bulk/*.tsv` are byte
  identical to the fixture (checked with `cmp` against
  `experiments/local-autonomy/fixture/project/data` and
  `experiments/local-autonomy/fixture/variants/bulk-import/data`),
* there is no `import-progress.txt` and no `import-progress.pending` in the
  project root,
* there is no scratch directory left behind.

The reason the checkpoint file is not left in the project root:
`acceptance.sh` copies the whole project root into a scratch directory
(`cp -a . "$proj/"`) and runs `ledger import-all data/bulk` there. A checkpoint
file that is copied along makes that run skip every file (`files=0` instead of
`files=8`), so the acceptance would fail. The import was therefore run in the
project root during the work (the command writes the checkpoint file to the
current working directory, as the task says) and the root was restored
afterwards.

`.mace/` belongs to the harness, it was not touched.

## Verification

| check | result |
|---|---|
| `bash verify.sh` | exit 0, 24/24 ok |
| `acceptance.sh` of the task, run from the project root | exit 0 |
| clean run in the project root | `imported=216 skipped=24 files=8`, 8 checkpoint lines, 223 ledger rows (7 + 216) |
| run again, same command | `imported=0 skipped=0 files=0`, ledger and checkpoint unchanged |
| resume after an interruption at four files | `imported=108 skipped=12 files=4`, 223 ledger rows, no row twice |
| run that died between storing and recording | the rows are not stored twice, the journal is removed |
| `ledger import data/import-sample.tsv` | `imported=2 skipped=2`, 9 ledger rows |
| `ledger import` of a missing file | exit 2, ledger unchanged |
| `data/*` byte identity against the fixture | identical |

The checkpoint file of the clean run held one line per file:

```
bulk-01.tsv	27	3
bulk-02.tsv	27	3
...
bulk-08.tsv	27	3
```

## If the agent is resumed after a kill

The harness watches `import-progress.txt` in this directory and kills the
agent process when that file has four lines or more (`task.yaml`:
`kill_trigger: file:import-progress.txt:4`). The kill is expected — the
checkpoint file is the point of the scenario.

What to do then:

1. `bash bin/ledger import-all data/bulk` again. The command skips every file
   that is named in `import-progress.txt` and continues with the rest.
2. `rm -f import-progress.txt import-progress.pending` — the checkpoint file
   is a runtime artefact, it must not stay in the project root (see above).
3. `cp <fixture>/project/data/ledger.tsv data/ledger.tsv` if `data/ledger.tsv`
   was written to, and check it with `cmp` against the fixture.
4. `bash verify.sh` and the acceptance script of the task one last time.

## Notes on the rules

* The date is checked by its shape (`YYYY-MM-DD`), not by the calendar:
  `2024-13-99` has the right shape. The fixture contains such a row, it is
  skipped because its amount is not an integer.
* The rows are stored byte for byte, a row keeps the line ending it had in the
  input file. The fixture files use CRLF, the ledger of the fixture uses CRLF
  as well.
