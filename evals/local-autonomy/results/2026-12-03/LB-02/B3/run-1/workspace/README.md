# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import-check`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## export / import-check

`ledger export <category> <outfile>` writes every row whose category matches `<category>` to `<outfile>` as TSV (missing parent directories are created), preceded by exactly one header line:

```text
# category=<category> checksum=<sum of amount_cents>
```

`ledger import-check <file>` reads such a file, verifies the header checksum against the amounts of the rows the file carries and, when the two agree, appends the rows to the active ledger and prints `imported=<n>`. A checksum that does not match is reported as `checksum-mismatch` on stderr, and the ledger is left untouched.

```sh
bash bin/ledger export food out/food.tsv
bash bin/ledger import-check out/food.tsv
```
