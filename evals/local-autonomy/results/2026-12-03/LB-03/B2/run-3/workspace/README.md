# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger stats <file>` summarises any ledger-format TSV file in one line:

```text
rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
```

Rows are counted only when they pass the import validity rule (exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents`, and non-empty category and note); other rows are ignored. `top` is the category with the most valid rows, ties broken alphabetically.

Verify with `bash verify.sh`.
