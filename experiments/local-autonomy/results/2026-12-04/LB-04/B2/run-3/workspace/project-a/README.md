# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## `ledger export <file>`

Writes every ledger row to `<file>` as TSV — one row per line, four
tab-separated fields, no header line — and prints `exported=<n>` with the
number of rows written. The ledger itself is never modified: the rows are
copied into a temporary file next to the target and that file is moved into
place, so an interrupted export cannot corrupt the ledger. Missing parent
directories are created; exporting over the active ledger is refused.
