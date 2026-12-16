# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## export

```text
ledger export <category> <outfile>
```

Writes every ledger row whose category matches `<category>` exactly to `<outfile>`
as TSV, preceded by exactly one header line:

```text
# category=<category> checksum=<N>
```

`<N>` is the sum of `amount_cents` over the exported rows (0 when no row
matches). The rows keep their four original fields. Missing parent directories
of `<outfile>` are created. The file is written atomically.

## import-check

```text
ledger import-check <file>
```

Reads a file produced by `export`, recomputes the checksum from the rows it
contains and compares it with the checksum in the header. On a mismatch it
prints `checksum-mismatch` to stderr, exits 1 and leaves the ledger untouched.
On success it appends the rows to the active ledger and prints `imported=<n>`
on stdout, where `<n>` is the number of imported rows.

## Exit codes

- `0` — success
- `1` — checksum mismatch (or a malformed import file)
- `2` — usage error
