# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## export / import-check pipeline

`ledger export <category> <outfile>` writes every row whose category matches `<category>` exactly to `<outfile>` (tab-separated, original fields kept), preceded by exactly one header line:

```text
# category=<category> checksum=<N>
```

`<N>` is the sum of `amount_cents` over the exported rows (`0` when no row matches). Parent directories of `<outfile>` are created when missing.

`ledger import-check <file>` reads such a file, recomputes the checksum from the rows the file actually contains and compares it with the header. On mismatch it prints `checksum-mismatch` to stderr, exits 1 and leaves the ledger untouched. On success it appends the rows to the active ledger and prints `imported=<n>` on stdout.

```bash
bash bin/ledger export food /tmp/food.tsv                   # header checksum 5100, 5 rows
LEDGER_FILE=/tmp/ledger.tsv bash bin/ledger import-check /tmp/food.tsv   # -> imported=5
```
