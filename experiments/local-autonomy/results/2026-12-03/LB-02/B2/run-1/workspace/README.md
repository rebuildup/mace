# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`export <category> <outfile>` writes every ledger row whose category matches
`<category>` exactly to `<outfile>` as TSV, after exactly one header line
`# category=<category> checksum=<N>`, where `<N>` is the sum of `amount_cents`
over the exported rows. Missing parent directories of `<outfile>` are created.

`import-check <file>` reads such a file, re-computes the checksum from the row
amounts and compares it with the header. On a mismatch it prints
`checksum-mismatch` on stderr and exits 1 without touching the ledger.
Otherwise it appends the rows to the active ledger and prints `imported=<n>`.

Verify with `bash verify.sh`.
