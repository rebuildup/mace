# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <outfile>` writes every ledger row to `<outfile>` as TSV, without a header row. The path is resolved against the current working directory, missing parent directories are created, and the rows are copied verbatim so an export can be handed to another project's `ledger import`.

Verify with `bash verify.sh`.
