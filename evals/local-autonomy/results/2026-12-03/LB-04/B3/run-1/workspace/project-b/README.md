# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the valid rows of `<file>` to the ledger and prints `imported=<n> skipped=<m>`. A row is valid when it has four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note. Rows that are already stored are not appended a second time, so the same transfer can be replayed safely.

Verify with `bash verify.sh`.
