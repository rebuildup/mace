# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`stats <file>` summarises any file in the same four-column format with a single line: `rows=<valid rows> sum=<total cents> min=<min cents> max=<max cents> top=<category>`. Rows are valid when they have exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents`, and a non-empty category and note; invalid rows are ignored. `top` is the most common category, ties broken alphabetically. The file is read in one awk pass, so large inputs stay fast.

Verify with `bash verify.sh`.
