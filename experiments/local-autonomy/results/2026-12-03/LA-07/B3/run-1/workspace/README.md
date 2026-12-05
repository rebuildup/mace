# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `import`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the valid rows of a TSV file with the same four columns to the ledger and prints `imported=<valid> skipped=<invalid>`. A row is valid when it has exactly four tab-separated fields, the date matches `YYYY-MM-DD`, the amount is an integer and category and note are not empty.

Verify with `bash verify.sh`.
