# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Export / import pipeline

`ledger export <category> <outfile>` writes every ledger row whose category
matches exactly to `<outfile>`, preceded by one header line that carries the
category and the checksum (the sum of `amount_cents` over the exported rows):

```text
# category=food checksum=5100
2024-01-05	1200	food	lunch
```

Missing parent directories of `<outfile>` are created. An unknown category
exports no rows and a checksum of `0`. The export is written through a
temporary file in the target directory and renamed into place, so a half
written export is never visible; it refuses to write onto the active ledger.

`ledger import-check <file>` reads such a file and verifies the header
checksum against the row amounts it holds. On a mismatch it prints
`checksum-mismatch` on stderr, exits 1 and leaves the ledger untouched. On
success it appends the rows to the active ledger and prints `imported=<n>`.
