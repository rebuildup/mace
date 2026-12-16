# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`export <file>` writes every ledger row to `<file>` as tab-separated values, one row per line and without a header, and prints `exported=<rows>`. The ledger itself is left unchanged.

Verify with `bash verify.sh`.
