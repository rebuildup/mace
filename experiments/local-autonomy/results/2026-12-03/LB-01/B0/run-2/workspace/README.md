# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `import`, `import-all`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Import

`ledger import <file>` reads one TSV file and stores its valid rows in the
ledger. A row is valid when it has exactly four tab separated fields, the date
matches `YYYY-MM-DD`, `amount_cents` is an integer and category and note are
not empty; every other row is skipped. The command prints one summary line:

```text
imported=<valid_row_count> skipped=<invalid_row_count>
```

`ledger import-all <dir>` does the same for every `*.tsv` file directly inside
`<dir>`, in sorted file name order, and prints one summary line:

```text
imported=<total_valid> skipped=<total_invalid> files=<processed_this_run>
```

The counts belong to the files this run processed. The command keeps a
checkpoint file `import-progress.txt` in the current working directory; every
processed file adds one line `<file name>\t<imported>\t<skipped>` to it. A
file whose name is in the checkpoint file is not processed again, so a run that
was interrupted continues where it stopped instead of storing a file twice.
The checkpoint file belongs to the directory the command runs in, not to the
ledger.

## Ledger rows

The importer stores the rows one per line and leaves the last row of the
ledger unterminated: the ledger then holds one row per line break plus the
last row. No empty row is created at the end and an append never has to split
a row that is stored already.
