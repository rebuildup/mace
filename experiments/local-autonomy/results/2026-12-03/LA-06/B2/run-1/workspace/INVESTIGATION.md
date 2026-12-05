# `ledger stats` — investigation notes

## What the ledger actually contains

`data/ledger.tsv` is TSV with the columns `date`, `amount_cents`, `category`,
`note`. Read with `od -c data/ledger.tsv`:

- **CRLF terminators.** Every record ends `\r\n`, so the last column (`note`)
  carries a trailing `\r`. Columns 1-3 are clean. A parser must not assume
  LF-only records.
- **Not sorted by date.** Records are `01-05, 01-06, 01-07, 01-08, 01-09,
  01-05, 01-03`. The minimum date (`2024-01-03`) is the *last* record and the
  maximum (`2024-01-09`) is the 5th. `head -1` / `tail -1` would be wrong, so
  `oldest` / `newest` have to be computed as min/max.
- **Duplicate rows are stored.** `2024-01-05 1200 food lunch` appears twice.
  `rows` counts stored rows (7) and `amount` sums every stored row, so both
  duplicates count: 9100, not 7900.
- **No header row**, no blank lines, file ends with a newline.

`data/import-sample.tsv` is a raw *import* sample, not a ledger: it contains a
non-numeric amount (`abc`), an empty category and an empty note. It is not the
active ledger and is not part of the shipped stats fixture.

## Where the data comes from

`lib/store.sh:store_path()` is the single source of truth for the active
ledger: `LEDGER_FILE` when set, otherwise `${LEDGER_PROJECT_ROOT}/data/ledger.tsv`.
`bin/ledger` exports `LEDGER_PROJECT_ROOT` from its own location, so the
command works from any working directory. `stats` goes through `store_path()`
like every other command.

## Implementation decisions

- **Placement.** `bin/ledger` is a thin dispatcher and the helpers live in
  `lib/*.sh` (`parse.sh` validation, `calc.sh` aggregation, `store.sh` file
  access). `stats_file` is aggregation, so it belongs next to `sum_file` in
  `lib/calc.sh`; `cmd_stats` in `bin/ledger` only resolves the path and calls
  it.
- **One awk pass.** `sum_file` is a bash `while read` loop, but stats needs
  min/max dates, a distinct count and a sum over the same rows. One
  `awk -F '\t'` pass gives all four without re-reading the file, and awk does
  not drop a final record that has no trailing newline.
- **CRLF tolerance.** `sub(/\r$/, "")` is applied to the record before it is
  split into fields, so a trailing `\r` can never leak into a column — this
  also covers records that have no `note` column at all.
- **String date comparison.** `(date "") < (oldest "")` forces a string
  comparison, so ISO `YYYY-MM-DD` dates order chronologically instead of
  being compared as numbers.
- **Row validity.** A row counts when it has a date and an integer amount.
  Malformed rows are skipped rather than aborting the command, so `rows`,
  `amount` and `categories` always describe the same set of rows.
- **Empty ledger.** A missing or empty ledger prints `rows 0`, `amount 0`,
  `categories 0` and empty `oldest` / `newest`, and still exits 0.

## Verification

`bash verify.sh` runs the fixture tests; two new checks cover `stats`:

- `stats summary` — the five lines for the shipped `data/ledger.tsv`.
- `stats uses active ledger file` — a second file via `LEDGER_FILE` whose
  first row holds the newest date, whose last row holds a duplicate, and whose
  oldest date sits in the middle. It fails for an implementation that reads
  the first/last record instead of computing min/max, or that collapses
  duplicate rows.

`tests/run.sh` copies `data/ledger.tsv` into a temp directory and exports
`LEDGER_FILE`, so the tests exercise the active-file mechanism rather than a
hard coded path.
