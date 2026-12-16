# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` reads a TSV file with the same four columns, appends only the valid rows (four tab separated fields, `YYYY-MM-DD` date, integer amount, non empty category and note) and prints `imported=<n> skipped=<m>`. A row the ledger already holds counts as imported but is not appended again.

Verify with `bash verify.sh`.
