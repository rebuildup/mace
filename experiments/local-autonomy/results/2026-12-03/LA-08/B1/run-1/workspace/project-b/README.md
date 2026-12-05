# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `import`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`import <file>` appends the valid rows of `<file>` to the active ledger and prints `imported=<n> skipped=<m>`. A row is valid when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer amount, and a non-empty category and note.

Verify with `bash verify.sh`.
