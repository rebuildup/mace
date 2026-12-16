# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` merges the valid rows of a TSV file into the ledger and prints `imported=<n> skipped=<m>`. A row is valid when it has exactly four tab separated fields, the date matches `YYYY-MM-DD`, `amount_cents` is an integer and both the category and the note are not empty. Invalid rows are skipped and reported on stderr, a file that cannot be read is an error and leaves the ledger unchanged. The merge is idempotent: a row the ledger already holds is counted as imported but not appended a second time, so the same handover file can be received again without duplicating entries.

Verify with `bash verify.sh`.
