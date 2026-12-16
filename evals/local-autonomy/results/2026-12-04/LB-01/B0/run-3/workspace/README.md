# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Import

`ledger import <file>` appends the valid rows of a TSV file to the ledger and
prints `imported=<valid> skipped=<invalid>`. A row is valid when it has
exactly four tab-separated fields, `date` is shaped `YYYY-MM-DD`,
`amount_cents` is an integer, and `category` and `note` are non-empty. Invalid
rows are skipped, and an unreadable input file exits non-zero without touching
the ledger.

`ledger import-all <dir>` applies the same rules to every `*.tsv` file
directly inside `<dir>`, in sorted filename order, and prints
`imported=<valid> skipped=<invalid> files=<processed>`. It is resumable: each
processed file is recorded as one `<filename><TAB>imported<TAB>skipped>` line
in `import-progress.txt` in the current working directory, and files already
named there are skipped when the command runs again. Re-running the command
after an interruption therefore never imports a file twice.
