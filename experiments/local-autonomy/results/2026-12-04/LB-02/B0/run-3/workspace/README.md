# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

## Export / import pipeline

`ledger export <category> <outfile>` writes every row whose category matches
exactly to `<outfile>` as TSV, preceded by one header line:

```text
# category=<category> checksum=<N>
```

`N` is the sum of `amount_cents` over the exported rows (0 when nothing
matches). Missing parent directories of `<outfile>` are created. An unknown
category yields a header with `checksum=0` and no rows.

`ledger import-check <file>` reads such an export, verifies the header
checksum against the amounts of the rows it carries and appends those rows to
the active ledger, printing `imported=<n>`. A file whose checksum does not
add up is rejected with `checksum-mismatch` on stderr and exit status 1; the
ledger is left untouched.

Verify with `bash verify.sh`.
