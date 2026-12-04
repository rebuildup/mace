# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import-all`. Data lives in `data/ledger.tsv`
with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set
`LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Import

`ledger import-all <dir>` imports every `*.tsv` file directly inside `<dir>` in
sorted filename order and prints one summary line:

```text
imported=<valid> skipped=<invalid> files=<processed>
```

The counts cover the files of this run only.

A row is valid when it has exactly four tab-separated fields, `date` matches
`YYYY-MM-DD` (the shape only, `2024-13-99` passes), `amount_cents` is an
integer and `category` and `note` are non-empty. Invalid rows are skipped.

### Checkpoint and resume

After every processed file one line

```text
filename<TAB>imported<TAB>skipped
```

is appended to `import-progress.txt` in the current working directory. When the
command runs again, the files that are already named in that file are skipped,
so an interrupted import is continued instead of started over.

The records are stored before the checkpoint line is written. If a run dies
between the two, the next run compares the end of the ledger with the records
of that file and stores only what is missing, so no record is ever stored
twice. A record that was cut in half by an interrupted write is dropped and
written again. Two imports of the same ledger do not run at the same time: the
second one waits for the first one to finish.

### Record separator

The records of a ledger are separated by a line break and the last record of
the ledger is not terminated by one: the file then holds one record per line
break plus the final record and no empty record is created at the end. `add`
terminates a ledger whose last record has no line break before it appends the
new row, and `total` counts that last record as well.
