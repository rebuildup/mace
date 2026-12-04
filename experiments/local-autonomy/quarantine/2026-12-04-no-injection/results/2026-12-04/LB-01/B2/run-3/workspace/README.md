# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

`ledger import <file>` appends the valid rows of one TSV file and prints
`imported=<valid_row_count> skipped=<invalid_row_count>`. A row is valid
when it has exactly four tab-separated fields, a `YYYY-MM-DD` date, an
integer `amount_cents` and a non-empty category and note.

`ledger import-all <dir>` imports every `*.tsv` file of a directory, in the
order of the file names, and prints
`imported=<valid_row_count> skipped=<invalid_row_count> files=<file_count>`.
Every file it processes is recorded in `import-progress.txt` in the current
working directory, one line per file: `<filename>\t<imported>\t<skipped>`.
A file that is named in that file is skipped, so an interrupted run can be
repeated: the run continues with the files that are not recorded yet and
stores no row twice.

Verify with `bash verify.sh`.
