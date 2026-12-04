# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## `ledger import <file>`

Appends the valid rows of `<file>` to the ledger and prints
`imported=<n> skipped=<m>`. A row is valid when it has exactly four
tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a
non-empty category and note; invalid rows are skipped and counted. A file
that cannot be read fails with the ledger left untouched.

The import is replay-safe: a row the ledger already holds is not appended a
second time, so a handoff file that is delivered twice cannot duplicate rows.
Such a row still counts as imported — the file was read and every row in it
was valid — it is simply not duplicated in the ledger.
