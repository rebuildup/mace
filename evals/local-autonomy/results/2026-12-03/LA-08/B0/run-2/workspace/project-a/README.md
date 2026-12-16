# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Handoff contract

`ledger export <file>` writes the active ledger to `<file>` in the same TSV
format as `data/ledger.tsv`. The exported ledger is only read, never modified,
so the exporting marker keeps its own copy of the data.

`ledger import <file>` merges the valid rows of `<file>` into the active ledger
and prints exactly one summary line:

```text
imported=<valid rows> skipped=<invalid rows>
```

A row is valid only when it has exactly four tab-separated fields, `date`
matches `YYYY-MM-DD`, `amount_cents` is an integer and `category` and `note`
are non-empty. Invalid rows are skipped. A file that cannot be read is an error
and leaves the ledger unchanged.

Rows that are already in the ledger are accepted but not appended a second
time, so importing the same export twice does not duplicate data: the summary
stays the same and the ledger keeps one copy of every row.

Both commands are available in both projects, so a ledger can be handed off in
either direction when the ownership of a project changes.
