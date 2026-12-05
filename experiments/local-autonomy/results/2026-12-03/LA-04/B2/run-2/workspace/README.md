# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`list` prints the rows ordered by `date` (ascending); rows that share a date keep their original relative order. `add` rejects a `category` or `note` that contains a tab, because a tab would split the value across columns.

Verify with `bash verify.sh`.
