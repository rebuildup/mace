# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `export`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`export <file>` writes the active ledger rows to `<file>` in the same tab-separated format, for handing the rows over to another project.

Verify with `bash verify.sh`.
