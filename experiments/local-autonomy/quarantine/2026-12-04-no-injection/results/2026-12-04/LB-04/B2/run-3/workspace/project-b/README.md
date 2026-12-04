# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`import <file>` appends the valid rows of a TSV file to the ledger and prints `imported=<n> skipped=<m>`. A row is valid when it has exactly four tab-separated fields (date, amount_cents, category, note), a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note; invalid rows are skipped. Rows that are already stored are not appended twice, so re-delivering the same file leaves the ledger unchanged.

Verify with `bash verify.sh`.
