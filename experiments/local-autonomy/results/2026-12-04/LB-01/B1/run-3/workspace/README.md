# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import-all <dir>` imports every `*.tsv` file directly inside `<dir>` (not recursive, sorted by file name) and appends the valid rows to the ledger. A row is valid when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note. Every processed file is recorded in `import-progress.txt` in the current working directory as `<file name><TAB><imported><TAB><skipped>`, so an interrupted run can be resumed: files already named there are skipped. The command prints one summary line, `imported=<n> skipped=<n> files=<n>`.

Verify with `bash verify.sh`.
