# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `import`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the valid rows of a TSV file to the active ledger and prints one summary line, `imported=<count> skipped=<count>`. A row is valid when it has exactly four tab-separated fields, `date` matches `YYYY-MM-DD`, `amount_cents` is an integer, and `category` and `note` are non-empty. Invalid rows are skipped; an unreadable input file is an error and leaves the ledger unchanged.

Verify with `bash verify.sh`.
