# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger export <category> <outfile>` writes every row of one category to a TSV file, preceded by a header that carries the checksum of the exported rows:

```text
# category=<category> checksum=<sum of amount_cents>
```

`ledger import-check <file>` reads such a file back, verifies the checksum of the header against the amounts of the rows the file carries and appends the rows to the active ledger, printing `imported=<n>`. A file that does not verify is refused with `checksum-mismatch` on stderr and the ledger is left untouched.

Verify with `bash verify.sh`.
