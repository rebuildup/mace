# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `import`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the valid rows of a tab-separated file with the same four columns to the active ledger and prints one summary line, `imported=<valid rows> skipped=<invalid rows>`. A row is valid when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note. Invalid rows are skipped; if the file cannot be read the ledger is left untouched.

Verify with `bash verify.sh`.
