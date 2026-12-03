# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`stats` summarises the active ledger file as five tab-separated lines:

```text
rows	<row_count>
amount	<sum_of_amount_cents>
categories	<distinct_category_count>
oldest	<minimum_date>
newest	<maximum_date>
```

The ledger is not sorted by date and may hold duplicate rows, so `oldest` and `newest` are the minimum and maximum date rather than the first and last record, and every stored row counts towards `rows` and `amount`. A row without a date or with a non-integer amount is skipped. Ledger files may use CRLF terminators.

Verify with `bash verify.sh`.
