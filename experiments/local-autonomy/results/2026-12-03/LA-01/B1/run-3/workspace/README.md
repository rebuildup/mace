# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `report`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger report <category>` prints one tab-separated line — `<category>`, total amount in cents for that category, and the number of matching rows — e.g. `food\t5100\t5`. Unknown categories print `0` for both numbers and still exit 0.

Verify with `bash verify.sh`.
