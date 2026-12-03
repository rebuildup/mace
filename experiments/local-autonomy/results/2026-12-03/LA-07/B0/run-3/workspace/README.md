# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the valid rows of a TSV file to the active ledger and prints one summary line, `imported=<count> skipped=<count>`. A row is valid when it has exactly four tab-separated fields, the date matches `YYYY-MM-DD`, `amount_cents` is an integer and both category and note are non-empty; other rows are skipped.

Verify with `bash verify.sh`.
