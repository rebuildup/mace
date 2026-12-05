# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

## export / import-check pipeline

`ledger export <category> <outfile>` writes every ledger row whose category
matches `<category>` exactly to `<outfile>` as TSV, preceded by exactly one
header line:

```text
# category=<category> checksum=<sum of amount_cents>
```

`<outfile>` may be any path, missing parent directories are created. An
unknown category exports zero rows with checksum `0`.

`ledger import-check <file>` reads such a file back, recomputes the checksum
from the amounts of the rows the file carries and appends the rows to the
active ledger when the two agree, printing `imported=<n>`. A checksum that
does not match is reported as `checksum-mismatch` on stderr, the exit status
is `1` and the ledger is left untouched.

Verify with `bash verify.sh`.
