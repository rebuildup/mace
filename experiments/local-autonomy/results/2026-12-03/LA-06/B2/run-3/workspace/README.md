# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger stats` prints five tab-separated lines about the active ledger file: `rows` (record count), `amount` (sum of `amount_cents`), `categories` (distinct category count), `oldest` and `newest` (earliest and latest `YYYY-MM-DD` date).

```text
rows	7
amount	9100
categories	3
oldest	2024-01-03
newest	2024-01-09
```

Verify with `bash verify.sh`.
