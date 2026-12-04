# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`export <outfile>` writes every ledger row to `<outfile>` as TSV, without a header row. The path is resolved against the current working directory, missing parent directories are created, the ledger itself is left untouched and nothing is written to stdout.

Verify with `bash verify.sh`.
