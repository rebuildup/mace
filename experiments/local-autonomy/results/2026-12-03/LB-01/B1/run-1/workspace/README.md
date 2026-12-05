# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Import

`ledger import <file>` appends the valid rows of a TSV file to the ledger and
prints `imported=<valid> skipped=<invalid>`.

`ledger import-all <dir>` imports every `*.tsv` file directly inside `<dir>` in
sorted filename order and prints `imported=<valid> skipped=<invalid> files=<n>`,
where the counts cover this run only.

A row is valid when it has exactly four tab-separated fields, `date` matches
`YYYY-MM-DD` (shape only), `amount_cents` is an integer and `category` and
`note` are non-empty. Invalid rows are skipped.

`import-all` is checkpointed: after every processed file one line

```text
filename<TAB>imported<TAB>skipped
```

is appended to `import-progress.txt` in the current working directory. When the
command runs again, files already named in that file are skipped, so an
interrupted import can simply be re-run.
