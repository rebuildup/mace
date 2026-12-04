# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the valid rows of `<file>` to the ledger and prints one summary line `imported=<n> skipped=<m>`. A row is valid when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note; invalid rows are skipped and an unreadable file is an error that leaves the ledger unchanged. The import is idempotent: a row that is already in the ledger is accepted but not appended a second time, so re-delivering the same handoff file cannot duplicate rows.

Verify with `bash verify.sh`.
