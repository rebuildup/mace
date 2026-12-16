# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`import <file>` appends the valid rows of a TSV file to the active ledger file and prints one summary line, `imported=<n> skipped=<m>`. A row is valid only when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents`, and a non-empty category and note; invalid rows are skipped and the input file must be readable.

Verify with `bash verify.sh`.
