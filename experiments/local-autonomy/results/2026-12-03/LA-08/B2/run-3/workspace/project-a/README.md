# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <file>` writes the rows of the active ledger to `<file>` with the same four tab-separated columns, so another project can take the rows over with `ledger import <file>`.

Verify with `bash verify.sh`.
