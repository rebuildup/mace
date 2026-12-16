# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`list` prints the rows sorted by `date` ascending, keeping the file order of rows that share a date. `add` rejects a `category` or a `note` that contains a tab character, since a tab would corrupt the column layout.

Verify with `bash verify.sh`.
