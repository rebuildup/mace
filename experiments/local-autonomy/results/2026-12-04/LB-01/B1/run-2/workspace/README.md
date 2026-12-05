# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Import commands

`ledger import <file>` reads one TSV file and appends every valid row to the ledger.
`ledger import-all <dir>` does the same for every `*.tsv` file directly inside `<dir>`, in sorted file name order
(no recursion), and is resumable.

A row is valid when it has exactly four tab separated fields, `$1` is a `YYYY-MM-DD` date (shape only, so
`2024-13-99` qualifies), `$2` is an integer amount in cents (optional sign) and `$3`/`$4` (category, note) are not
empty. Invalid rows are skipped and counted, valid rows are appended byte for byte, so the source date and the line
terminator are preserved.

`import-all` prints exactly one summary line to stdout:

```text
imported=<valid rows> skipped=<invalid rows> files=<files processed in this run>
```

Diagnostics go to stderr.

### Checkpoint and resume

`import-all` appends one line per processed file to `import-progress.txt` in the current working directory:

```text
<TAB><imported><TAB><skipped>
```

A file whose name already appears in `import-progress.txt` is skipped, so the command can be re-run after an
interruption without importing a file twice. `files=` in the summary counts only the files processed in that run.

While a file is being stored, `import-progress.pending` (same directory) holds a write-ahead record of the file name
and the number of ledger rows before the append. If a run dies between the append and the checkpoint line, the next
run rolls the ledger back to that row count and imports the file again. Both files are removed when the run finishes.
