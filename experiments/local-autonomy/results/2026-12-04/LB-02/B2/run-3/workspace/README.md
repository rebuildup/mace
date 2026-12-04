# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <category> <outfile>` writes every row of one category to a TSV file, preceded by a `# category=<category> checksum=<sum>` header. `ledger import-check <file>` verifies that checksum against the rows in the file and, when it matches, appends them to the active ledger.

Verify with `bash verify.sh`.
