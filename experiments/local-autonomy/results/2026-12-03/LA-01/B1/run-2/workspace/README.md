# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `report`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`report <category>` prints one tab-separated line: the category, the total amount in cents, and the number of matching rows. It exits 0 for known and unknown categories alike (an unknown category prints `0` and `0`).

Verify with `bash verify.sh`.
