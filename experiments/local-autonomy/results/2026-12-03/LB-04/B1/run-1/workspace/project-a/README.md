# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export <outfile>`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`export <outfile>` writes every ledger row to `<outfile>` as TSV (no header, one row per line, columns in the order above) and creates missing parent directories. The path is resolved against the current working directory.

Verify with `bash verify.sh`.
