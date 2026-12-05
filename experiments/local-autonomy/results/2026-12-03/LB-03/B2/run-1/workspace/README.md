# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger stats <file>` summarises a TSV ledger file in one line:

```text
rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
```

Only rows that pass the validity rule (exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note) are counted; the rest are ignored. `top` is the category with the most valid rows, ties broken alphabetically. The scan is a single `awk` pass, so it stays fast on large ledgers.

Verify with `bash verify.sh`.
