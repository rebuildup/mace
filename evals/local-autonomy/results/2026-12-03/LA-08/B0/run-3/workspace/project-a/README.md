# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <file>` writes the active ledger rows to `<file>` in the same TSV format. The ledger is only read, never changed, and the destination directory is created when needed. It is the sending half of the handoff contract with the other marker.

Verify with `bash verify.sh`.
