# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Import

`ledger import <file>` appends the valid rows of one TSV file to the ledger and
prints `imported=<valid> skipped=<invalid>`. A file that cannot be read is an
error, the ledger is not touched then.

`ledger import-all <dir>` imports every `*.tsv` file directly inside `<dir>`,
in sorted file name order, and prints
`imported=<valid> skipped=<invalid> files=<processed>`.

A row is valid when it has exactly four tab separated fields, a date that
matches `YYYY-MM-DD`, an integer `amount_cents` and a non-empty category and
note. Invalid rows are skipped. The valid rows are copied byte for byte into
the ledger.

## The checkpoint file

`ledger import-all` records every file it processes in `import-progress.txt`
in the current working directory, one line per file:

```text
filename <TAB> imported <TAB> skipped
```

A file that is named in the checkpoint file is never imported a second time:
the command skips it, so an interrupted run can simply be repeated. The
summary of such a run counts only the files that were processed in that run.

The rows of a file are stored before the file is recorded, so a recorded file
always has its rows in the ledger. `import-progress.pending` in the current
working directory is the write ahead log that closes the window between the
two steps: it names the file that was being stored and the size of the ledger
before it. It exists only while a file is being stored.
