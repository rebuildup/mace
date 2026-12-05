# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`stats` summarises the active ledger file as five tab-separated lines: `rows`, `amount` (sum of amount_cents), `categories` (distinct non-empty categories), `oldest` and `newest` (dates).

Verify with `bash verify.sh`.
