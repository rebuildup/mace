# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger stats <file>` prints one summary line for the valid rows of a TSV file
(`rows=`, `sum=`, `min=`, `max=`, `top=`). Rows are valid when they have exactly
four tab-separated fields, a `YYYY-MM-DD` date, an integer `amount_cents` and a
non-empty category and note; invalid rows are ignored. `top` is the category with
the most valid rows, ties broken alphabetically (`-` when there are none). The
file is scanned in a single pass, so large files stay fast.

Verify with `bash verify.sh`.
