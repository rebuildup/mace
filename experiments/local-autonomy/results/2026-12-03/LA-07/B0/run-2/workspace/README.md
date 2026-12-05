# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`import <file>` appends the valid rows of a TSV file (same four columns) to the ledger and prints one summary line, `imported=<n> skipped=<n>`. A row is valid only when it has exactly four tab-separated fields, `date` matches `YYYY-MM-DD`, `amount_cents` is an integer, and `category` and `note` are non-empty. Other rows are skipped. If the file cannot be read the command exits non-zero and the ledger is left unchanged.

Verify with `bash verify.sh`.
