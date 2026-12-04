# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger stats <file>` prints one line of aggregate statistics for a TSV file:

```text
rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
```

A row counts as valid when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note; invalid rows are ignored entirely. `top` is the category with the most valid rows (ties broken alphabetically) and is `-` when no row is valid. The file is read in a single `awk` pass.

Verify with `bash verify.sh`.
