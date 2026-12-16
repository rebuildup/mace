# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `report`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`report <category>` prints a single tab-separated line `<category>\t<total_amount_cents>\t<matching_row_count>`, and exits 0 for categories with no matching rows (`<category>\t0\t0`).

Verify with `bash verify.sh`.
