# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `stats`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`stats <file>` scans the given TSV file and prints one line `rows=<n> sum=<cents> min=<min> max=<max> top=<category>` over its valid rows (invalid rows are ignored). It reads the path given on the command line, not `LEDGER_FILE`.

Verify with `bash verify.sh`.
