# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` reads a TSV file with the same four columns and appends
only the valid rows to the active ledger file, then prints one summary line:

```text
imported=<valid_row_count> skipped=<invalid_row_count>
```

A row is valid when it has exactly four tab separated fields, the date matches
`YYYY-MM-DD`, the amount is an integer and both the category and the note are
non-empty. Invalid rows are skipped and reported on stderr. The transfer is
idempotent: a row that is already in the ledger is not appended again, so the
same handover file can be received repeatedly without duplicating entries.

Verify with `bash verify.sh`.
