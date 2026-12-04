# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import <file>`. `import` appends the valid rows of `<file>` to the ledger and prints `imported=<n> skipped=<m>`. A valid row has exactly four tab-separated fields (date, amount_cents, category, note), a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note; every other row is skipped. `<file>` is resolved against the current working directory. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.
