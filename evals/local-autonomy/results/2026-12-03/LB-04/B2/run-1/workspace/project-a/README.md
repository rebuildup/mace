# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <outfile>` writes every row of the ledger to `<outfile>` as TSV without a header row, so that another project can read the file back with `ledger import`. A missing destination directory is created and the file is written through a temporary file, so an interrupted export leaves no half written handover file behind. Exporting onto the active ledger is refused, an export can never truncate the ledger it reads from.

Verify with `bash verify.sh`.
