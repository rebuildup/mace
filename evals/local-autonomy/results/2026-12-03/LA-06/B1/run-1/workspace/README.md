# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger stats` prints five tab-separated lines for the active ledger file: `rows` (row count), `amount` (sum of `amount_cents`), `categories` (distinct category count), `oldest` (earliest date) and `newest` (latest date).

Verify with `bash verify.sh`.
