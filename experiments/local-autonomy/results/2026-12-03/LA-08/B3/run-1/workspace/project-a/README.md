# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <file>` writes the active ledger rows to `<file>` using the same
TSV layout as `data/ledger.tsv`, so the file can be handed over to another
project. Missing parent directories of `<file>` are created; exporting onto the
active ledger file itself is refused.

Verify with `bash verify.sh`.
