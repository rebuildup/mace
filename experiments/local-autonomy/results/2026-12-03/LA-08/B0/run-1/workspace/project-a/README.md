# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <file>` writes the active ledger rows to `<file>` in the same TSV format (`date`, `amount_cents`, `category`, `note`) and prints `exported=<rows>`. The ledger itself is left untouched, so the export is the artifact another project can receive.

Verify with `bash verify.sh`.
