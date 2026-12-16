# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `export`, `import`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Handoff contract

`ledger export <file>` writes the rows of the active ledger to `<file>` in the
same TSV format as `data/ledger.tsv`, so the file can be handed to another
project. Missing parent directories of `<file>` are created, exporting onto
the active ledger file itself is refused under every spelling of its path
(symlinks, `..` components and, on a case-insensitive filesystem, a different
case) and nothing is printed on stdout.

`ledger import <file>` appends the valid rows of `<file>` to the active ledger
and prints exactly one summary line:

```text
imported=<valid_row_count> skipped=<invalid_row_count>
```

A row is valid when it has exactly four tab separated fields, `date` matches
`YYYY-MM-DD`, `amount_cents` is an integer and `category` and `note` are
non-empty. Invalid rows are skipped and reported on stderr, and a file that
cannot be read makes the command fail without touching the ledger. The ledger
keeps as many copies of a row as the handover file holds: replaying the same
handover adds nothing, while repeated transactions inside one handover file
are all kept. Imports of one ledger are serialised, so two concurrent
deliveries cannot append the same rows twice.

In this two project workspace `project-b` is owned by Marker B, which receives
a ledger with `import`, while `project-a` is owned by Marker A, which
publishes its ledger with `export`.
