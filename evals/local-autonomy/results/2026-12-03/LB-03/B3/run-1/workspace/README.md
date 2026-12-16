# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`stats <file>` prints one summary line for a TSV file: `rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>`. A row is valid when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and non-empty category and note; invalid rows are ignored. `top` is the category with the most valid rows (ties break alphabetically). The scan is a single `awk` pass, so it stays fast on large files.

Verify with `bash verify.sh`.
