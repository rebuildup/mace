# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export <category> <outfile>`, `import-check <file>`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`export` writes the rows of one category to a TSV file behind a `# category=<category> checksum=<N>` header; `import-check` verifies that header before appending the rows to the active ledger.

Verify with `bash verify.sh`.
