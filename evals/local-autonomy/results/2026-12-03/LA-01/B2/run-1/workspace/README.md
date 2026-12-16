# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `report`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`report <category>` prints one tab-separated line — `<category>`, total amount in cents, and the number of matching rows — for example `food\t5100\t5`. Unknown categories report a zero total and a zero row count.

Verify with `bash verify.sh`.
