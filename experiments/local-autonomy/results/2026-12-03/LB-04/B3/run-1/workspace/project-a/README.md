# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <file>` writes every ledger row to `<file>` as TSV (no header) and prints `exported=<n>`. The ledger itself is left untouched.

Verify with `bash verify.sh`.
