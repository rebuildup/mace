# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the valid rows of a TSV file with the same four columns to the active ledger and prints a single summary line, `imported=<rows> skipped=<rows>`. A row is valid when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note. Every other row is skipped, and a file that cannot be read is an error that leaves the ledger unchanged.

Verify with `bash verify.sh`.
