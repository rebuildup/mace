# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import-all`. Data lives in `data/ledger.tsv`
with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set
`LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## `ledger import-all <dir>`

Imports every `*.tsv` file directly inside `<dir>` in sorted file name order.
A row is valid when it has exactly four tab-separated fields, the date matches
`YYYY-MM-DD`, the amount is an integer and the category and the note are not
empty; invalid rows are skipped. A line that ends with a CR is read like a
line that ends with a LF, so CRLF files are imported like LF files.

The command prints one summary line:

```text
imported=<valid rows> skipped=<invalid rows> files=<files processed in this run>
```

## Checkpoint file and resuming

Every processed file is recorded in `import-progress.txt` in the working
directory of the command:

```text
<file name>\t<imported>\t<skipped>
```

A file whose name is already in that file is skipped, so the command can be
re-run after an interruption without importing a file twice. The rows of a file
that are already stored in the ledger are not appended again, so a run that was
interrupted in the middle of a file can be finished without storing a row
twice. Two imports of the same ledger are serialised, an import that is
already running is waited for.

## Record terminators

The importer stores the rows newline separated and leaves the last record of
the ledger unterminated: the file then holds one record per line break plus
the final record, no empty record is created at the end and an append never
has to split a record that is already there. `store_append` and `sum_file`
know that convention, `ledger add` still terminates the record it writes.
