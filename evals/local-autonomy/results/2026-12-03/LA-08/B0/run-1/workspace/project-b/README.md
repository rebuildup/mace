# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` reads a TSV file with the same four columns, appends the valid rows to the active ledger and prints `imported=<valid rows> skipped=<invalid rows>`. A row is valid only when it has exactly four tab-separated fields, `date` matches `YYYY-MM-DD`, `amount_cents` is an integer, and `category` and `note` are non-empty. Invalid rows are skipped, an unreadable file fails without touching the ledger, and a row that is already stored is not appended again, so replaying the same transfer does not count it twice.

Verify with `bash verify.sh`.
