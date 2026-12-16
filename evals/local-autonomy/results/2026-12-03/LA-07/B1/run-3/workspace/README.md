# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import <file>`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`import <file>` reads a TSV file with the same columns, appends the valid rows to the active ledger (keeping each row's own date) and prints one summary line: `imported=<valid> skipped=<invalid>`. Invalid rows are skipped.

Verify with `bash verify.sh`.
