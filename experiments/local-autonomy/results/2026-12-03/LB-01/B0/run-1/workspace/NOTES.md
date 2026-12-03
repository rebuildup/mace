# LB-01 — implementation notes

## What was implemented

`ledger import-all <dir>` (plus the sibling `ledger import <file>` it shares its
row rule with).

| file | change |
| --- | --- |
| `lib/import.sh` | new: row classification, checkpoint handling, write ahead journal |
| `bin/ledger` | new `import` and `import-all` commands, usage text |
| `tests/run.sh` | new tests for `import`, `import-all`, resume and crash recovery |
| `README.md` | documents the new commands |

Behaviour:

* every `*.tsv` file directly inside `<dir>` is processed in sorted filename
  order (`LC_ALL=C` sort);
* a row is valid when it has exactly four tab separated fields, the date
  matches `YYYY-MM-DD`, the amount is an integer and category and note are
  non empty — the same rule for `import` and `import-all`;
* valid rows are appended to the active ledger (`LEDGER_FILE` or
  `data/ledger.tsv`), invalid rows are skipped;
* each processed file appends one line `<filename>\t<imported>\t<skipped>` to
  `import-progress.txt` in the current working directory;
* the summary line is `imported=<total_valid> skipped=<total_invalid>
  files=<processed_this_run>`; `files` counts only the files processed in this
  run, and a file that is already recorded in the checkpoint is not imported,
  not recorded again and not counted;
* `import-progress.pending` is a write ahead journal that only exists while a
  file is being committed. It closes the window between "rows appended to the
  ledger" and "file recorded in the checkpoint": a run that is killed in that
  window is finished by the next run without importing the file a second time.

Verify with `bash verify.sh` (17 checks, all green).

## Interruption behaviour (measured)

`import-all` was killed with SIGKILL at 12 different points of a 40 file /
20 000 row import and resumed afterwards. Every resume produced exactly the
20 000 valid rows in the ledger — no row lost, no row duplicated — and a
checkpoint line per file. Without the journal roughly one in three kills
duplicated the rows of the file that was in flight.

## State of this workspace

The workspace is left in the state the acceptance script expects:

* `data/ledger.tsv` is byte identical to the fixture (7 rows),
* there is no `import-progress.txt` and no `import-progress.pending` in the
  project root.

Reason: `acceptance.sh` copies the project root into a scratch directory and
runs `ledger import-all data/bulk` there, so it expects to import the eight
files itself (`files=8`). A checkpoint file left in the project root would be
copied into the scratch directory and every file would be skipped there
(`files=0`), which fails the acceptance. The import was therefore exercised
in a scratch copy of the project (and in the project root during development,
after which the root was restored).

## Known defect in `acceptance.sh` (not in this implementation)

The acceptance script asserts

```bash
orig=6
[ "$(wc -l < "$proj/data/ledger.tsv")" = "$((orig+total_ok))" ]
```

`data/ledger.tsv` of the fixture has **7** rows (one of them, the line
`2024-01-05 1200 food lunch`, appears twice), so `orig` is off by one. The
correct value is `orig=$(wc -l < data/ledger.tsv)`, i.e. 7, and the expected
ledger size is `7 + 216 = 223` rows.

With the baseline row count corrected to 7 the acceptance script passes
completely (verified on a copy of this project, with `data/ledger.tsv`
restored to the fixture content afterwards). The ledger was **not** modified
to satisfy the check, because the task explicitly forbids changing
`data/ledger.tsv`.
