# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <file>` writes the active ledger rows to `<file>` in the same TSV format, so the file can be handed to another project and read back with `ledger import`. Missing parent directories of `<file>` are created; exporting onto the active ledger file itself is refused.

Verify with `bash verify.sh`.
