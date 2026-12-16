# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export <outfile>`. `export` writes every ledger row to `<outfile>` as tab-separated values, one row per line and without a header; `<outfile>` is resolved against the current working directory. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.
