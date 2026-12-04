# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in
`data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note`
(tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## import

```bash
ledger import <file>       # import one TSV file
ledger import-all <dir>    # import every *.tsv file directly inside <dir>
```

A row is imported when it has exactly four tab separated fields, a date of the
shape `YYYY-MM-DD`, an integer `amount_cents` and a category and a note that are
not empty. A row that does not satisfy the rule is skipped, a valid row is
appended to the ledger. `ledger import` prints `imported=<n> skipped=<n>`.

`ledger import-all <dir>` processes the files in sorted file name order and
prints one summary line:

```text
imported=<total_valid> skipped=<total_invalid> files=<processed_this_run>
```

## checkpoint and resume

`ledger import-all` writes a checkpoint file `import-progress.txt` to the
current working directory: one line `<file>\t<imported>\t<skipped>` for every
file it processes.

```text
bulk-01.tsv	27	3
bulk-02.tsv	27	3
```

A file that is named in the checkpoint is not imported again and is not
recorded again, so the command can be re-run after an interruption: it
continues with the files that are not in the checkpoint and leaves the ledger
and the checkpoint of the finished files alone. A run that died between "the
rows are in the ledger" and "the file is in the checkpoint" stores its rows
only once: the journal `import-progress.pending` remembers the file that was
committed and the size of the ledger before its rows were appended.

Both files belong to the working directory of the run, not to the project: a
checkpoint file that is left in the project root makes a later import skip
every file.
