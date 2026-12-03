# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`stats` prints five tab-separated lines describing the active ledger: `rows`, `amount` (sum of `amount_cents`), `categories` (distinct categories), `oldest` and `newest` (ISO dates).

Verify with `bash verify.sh`.
