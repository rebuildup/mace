# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `report`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`report <category>` prints exactly one tab-separated line: `<category>\t<total_amount_cents>\t<matching_row_count>`. A category that matches no row reports `0` and `0`.

Verify with `bash verify.sh`.
