# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Export and import pipeline

`ledger export <category> <outfile>` writes every row of the active ledger whose
category matches exactly to `<outfile>` (TSV, parent directories are created),
preceded by one header line `# category=<category> checksum=<N>`, where `N` is
the sum of `amount_cents` over the exported rows (0 when no row matches).

`ledger import-check <file>` reads such a file, verifies the header checksum
against the amounts of the rows it carries and, when they agree, appends the
rows to the active ledger and prints `imported=<rows>`. A file that does not
verify is reported as `checksum-mismatch` on stderr and the ledger is left
untouched.
