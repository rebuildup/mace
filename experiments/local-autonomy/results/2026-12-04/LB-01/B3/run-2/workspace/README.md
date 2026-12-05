# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`import-all <dir>` imports every `*.tsv` file directly inside `<dir>` in sorted filename order and prints `imported=<n> skipped=<n> files=<n>`. It records each processed file in `import-progress.txt` in the current working directory, so an interrupted run can be resumed: files already named there are skipped.

Verify with `bash verify.sh`.
