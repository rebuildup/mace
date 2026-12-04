# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`export <outfile>` writes every ledger row to `<outfile>` as TSV, without a header row, and prints `exported=<rows>`. The path is resolved against the current working directory, missing parent directories are created, and the ledger is only read, never modified.

Verify with `bash verify.sh`.
