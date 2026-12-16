# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`stats <file>` scans a TSV file in a single pass and prints one summary line: `rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>`. Only rows with four fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a non-empty category and note are counted; `top` is the most frequent category (ties broken alphabetically) and is `-` when no row is valid.

Verify with `bash verify.sh`.
