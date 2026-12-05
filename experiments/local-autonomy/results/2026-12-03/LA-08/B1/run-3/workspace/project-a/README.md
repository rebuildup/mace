# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <file>` writes the rows of the active ledger to `<file>` in the same
tab-separated format, without a header line. The path is resolved against the
current working directory, so the export can be handed to another project.

Verify with `bash verify.sh`.
