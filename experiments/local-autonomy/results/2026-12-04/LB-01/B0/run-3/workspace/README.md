# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Ledger file format

The ledger holds one row per line, the columns are separated by tabs. The rows
are separated by line breaks, the last row of the file carries no line break of
its own: a ledger with N rows has N-1 line breaks (`wc -l` reports N-1).
`ledger add` terminates the last row before it appends a new one, `ledger total`
counts the last row, so a ledger that was written by an import stays readable.

## Import

`ledger import <file>` reads one TSV file with the columns of the ledger, appends
the valid rows to the active ledger and prints one summary line:

```text
imported=<valid rows> skipped=<invalid rows>
```

`ledger import-all <dir>` does the same for every `*.tsv` file directly inside
`<dir>`, in sorted file name order. It is resumable: every file it processes is
recorded in `import-progress.txt` in the current working directory as
`<file>\t<imported>\t<skipped>`, and a file that is already named there is not
imported again and not recorded again. Its summary line is

```text
imported=<valid rows> skipped=<invalid rows> files=<files of this run>
```

`files` counts the files this run processed, not the files that were found in
the checkpoint.

A row is valid when it has exactly four tab separated fields, the date has the
`YYYY-MM-DD` shape, `amount_cents` is an integer and category and note are not
empty. Invalid rows are skipped.

## Interruption

`import-all` can be interrupted and re-run:

* `import-progress.txt` — the checkpoint, one line per processed file.
* `import-progress.pending` — the write ahead journal: it names the file that
  is committed at the moment and exists only while a file is in flight. It
  closes the window between "the rows are stored in the ledger" and "the file
  is recorded in the checkpoint": a run that is killed in that window is
  finished by the next run, which stores the missing rows only. No row is
  stored twice.
* `import-progress.lock` — serialises the imports that write the same ledger,
  so an import that is continued while an interrupted import is still running
  does not store the same rows twice. A lock whose owner is gone is taken over.
