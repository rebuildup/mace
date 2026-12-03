# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger stats` prints five tab-separated lines for the active ledger file: `rows`, `amount` (sum of `amount_cents`), `categories` (distinct count), `oldest` and `newest` date. Only well-formed rows are counted: exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents`, and non-empty `category` and `note`. Blank and malformed lines are ignored.

Verify with `bash verify.sh`.
