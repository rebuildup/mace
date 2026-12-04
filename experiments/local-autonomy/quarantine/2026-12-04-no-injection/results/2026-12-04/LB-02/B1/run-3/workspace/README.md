# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## export / import-check

`ledger export <category> <outfile>` writes every row whose category matches
`<category>` exactly to `<outfile>` as TSV, preceded by exactly one header
line that carries the checksum of the exported rows (the sum of their
`amount_cents`, `0` when no row matches):

```text
# category=<category> checksum=<N>
```

Missing parent directories of `<outfile>` are created; an unknown category
exports zero rows. The export refuses to write onto the active ledger.

`ledger import-check <file>` reads such a file back. It recomputes the
checksum from the rows the file carries and compares it with the header:

* checksum does not match (or the file carries a row that does not belong to
  the exported category): `checksum-mismatch` is printed on stderr, the exit
  status is 1 and the ledger is left untouched.
* checksum matches: the rows are appended to the active ledger and
  `imported=<n>` is printed on stdout, where `<n>` is the number of appended
  rows.
