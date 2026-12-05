# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`stats <file>` prints one line for a TSV file — `rows=<n> sum=<total> min=<min> max=<max> top=<category>` — counting only rows with four fields, a `YYYY-MM-DD` date, an integer amount and non-empty category/note.

Verify with `bash verify.sh`.
