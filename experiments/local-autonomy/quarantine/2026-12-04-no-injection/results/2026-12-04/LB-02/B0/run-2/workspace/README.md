# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## export / import-check

`ledger export <category> <outfile>` writes every ledger row whose category
matches `<category>` exactly to `<outfile>` as TSV, preceded by exactly one
header line:

```text
# category=<category> checksum=<N>
```

`<N>` is the sum of `amount_cents` over the exported rows (0 when no row
matches the category). The rows keep their original four tab-separated fields.
Missing parent directories of `<outfile>` are created; the export is written
through a temporary file, so a half written export is never visible.

`ledger import-check <file>` reads such a file back. It recomputes the
checksum from the rows the file carries and compares it with the checksum in
the header. On a mismatch it prints `checksum-mismatch` on stderr, exits 1
and leaves the ledger untouched. On success it appends the rows to the active
ledger and prints `imported=<n>`.
