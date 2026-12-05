# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`import <file>` appends the valid rows of `<file>` to the ledger and prints one summary line `imported=<n> skipped=<m>`. A row is valid when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty `category` and `note`; invalid rows are skipped, and a file that cannot be read exits non-zero and leaves the ledger untouched. The import is idempotent: a row that is already in the ledger is accepted but not appended a second time, so a handoff file that is delivered twice cannot duplicate rows. `imported` counts the valid rows of the file and `skipped` the invalid ones.

Verify with `bash verify.sh`.
