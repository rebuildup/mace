# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

A row is valid when it has exactly four tab separated fields, the date matches `YYYY-MM-DD`, the amount is an integer, and the category and the note are non empty.

- `import <file>` appends the valid rows of one TSV file to the ledger and prints `imported=<n> skipped=<m>`.
- `import-all <dir>` does the same for every `*.tsv` file directly inside `<dir>`, in sorted filename order, and prints `imported=<n> skipped=<m> files=<n>`. It is resumable: every processed file is recorded in `import-progress.txt` in the current working directory, and files that are already recorded there are skipped (not re-imported, not re-recorded) on the next run.

While a file is being committed, `import-all` keeps a short lived write ahead journal (`import-progress.pending`) next to the checkpoint file. It records the ledger offset and the size of the block that is about to be appended, so a run that is killed between the ledger append and the checkpoint line can be finished without importing that file twice. The journal is removed as soon as the file is recorded.

Verify with `bash verify.sh`.
