# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger stats <file>` prints one summary line over the valid rows of `<file>` (four tab-separated fields, `YYYY-MM-DD` date, integer `amount_cents`, non-empty category and note; other rows are ignored):

```text
rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
```

`top` is the category with the most valid rows (ties broken alphabetically); with no valid rows the line is `rows=0 sum=0 min=0 max=0 top=-`.

Verify with `bash verify.sh`.
