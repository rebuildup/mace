# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## export / import-check pipeline

Two commands form a pipeline that moves a set of rows between ledgers.

```sh
ledger export <category> <outfile>
```

Writes one header line followed by every ledger row whose category matches
`<category>` exactly, keeping the original four tab-separated fields:

```text
# category=<category> checksum=<N>
```

`<N>` is the sum of `amount_cents` over the exported rows (`0` when no row
matches). Parent directories of `<outfile>` are created when missing. The
command is silent on stdout.

```sh
ledger import-check <file>
```

Reads a file produced by `export`. The checksum in the header is recomputed
from the rows in the file (never from the header itself). On a mismatch the
command prints `checksum-mismatch` to stderr, exits 1 and leaves the ledger
untouched. On success it appends the rows to the active ledger and prints
`imported=<n>` on stdout.

The import is append-only: existing ledger rows are copied byte for byte and
the imported rows are added after them. Running the import twice appends the
rows twice, so import a frozen export artifact exactly once.

```sh
ledger export food exports/food.tsv          # phase A
ledger import-check exports/food.tsv         # phase B
```

Note: the header line always ends with a single `\n`. The row lines keep the
four original field values. The fixture data file uses CRLF line endings; the
carriage return belongs to the source line terminator rather than to the note
field, so it is not carried into the exported rows.
