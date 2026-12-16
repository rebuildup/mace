# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

## `ledger import-all <dir>`

Imports every `*.tsv` file directly inside `<dir>`, in sorted file name order. A row is imported when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note; other rows are skipped. Every imported file is recorded in `import-progress.txt` in the current working directory as `<name>\t<imported>\t<skipped>`.

The checkpoint makes the command resumable: a file that is already named in `import-progress.txt` is neither imported nor recorded again, and rows that were stored by an interrupted run are detected before the next rows are appended. The command prints one summary line: `imported=<valid rows> skipped=<invalid rows> files=<files processed in this run>`.

Verify with `bash verify.sh`.
