# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `import`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the rows of a TSV file with the same four columns to the active ledger and prints one summary line:

```text
imported=<valid_row_count> skipped=<invalid_row_count>
```

A row is valid when it has exactly four tab-separated fields, the date matches `YYYY-MM-DD`, `amount_cents` is an integer and both `category` and `note` are non-empty; every other row is skipped. The file is streamed, so a long import keeps a flat memory profile, and the ledger is only touched after the whole file has been read: if the file cannot be read the command exits non-zero and leaves the ledger unchanged.

Verify with `bash verify.sh`.
