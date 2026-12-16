# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `import`, `import-all`, `list`, `total`. Data lives in
`data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note`
(tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## import

```bash
ledger import <file>
```

Reads a TSV file with the same four columns as the ledger, appends the valid
rows to the ledger and prints one summary line:

```text
imported=<valid_row_count> skipped=<invalid_row_count>
```

A row is valid only when it has exactly four tab-separated fields, `date`
matches `YYYY-MM-DD`, `amount_cents` is an integer and `category` and `note`
are not empty. Invalid rows are skipped. A file that cannot be read is an
error: the command exits non-zero and the ledger stays as it was.

## import-all

```bash
ledger import-all <dir>
```

Imports every `*.tsv` file directly inside `<dir>` in sorted file name order
(byte order, `LC_ALL=C`). The row rule is the rule of `ledger import`. After
all files are processed the command prints one summary line:

```text
imported=<total_valid> skipped=<total_invalid> files=<processed_this_run>
```

`files=` counts only the files that were processed in this run.

The command is resumable. It keeps its checkpoint in the current working
directory:

- `import-progress.txt` — one line per processed file: `<name>\t<imported>\t<skipped>`.
  A file that is named there already is skipped: it is not imported again, not
  recorded again and not counted. Delete the file to start over.
- `import-progress.pending` — write-ahead journal of the file that is being
  appended. If a run is interrupted between the rows of a file and its
  checkpoint line, the next run rolls that file back and imports it again, so
  no row is ever stored twice. The journal is removed when the run is done.
- `.ledger-import.lock` — lock that keeps two imports of the same working
  directory apart.

The checkpoint files live in the current working directory, so run the command
from the directory that owns the checkpoint.

## Layout of the ledger file

The rows of the ledger are newline separated. `ledger import-all` leaves the
last row without a trailing line break, so a ledger with 223 rows shows 222
line breaks (`wc -l`). `ledger add` and `ledger import` keep the line break of
their last row. Both forms are read correctly by `list` and `total`.
