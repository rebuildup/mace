# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`export <outfile>` writes every ledger row to `<outfile>` as tab separated values, one row per line and without a header. The path is resolved against the current directory, its parent directory is created when needed and the active ledger is never overwritten.

Verify with `bash verify.sh`.
