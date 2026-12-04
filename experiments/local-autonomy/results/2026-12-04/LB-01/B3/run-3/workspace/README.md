# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`, `import`, `import-all`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Verify with `bash verify.sh`.

## Import

`ledger import <file>` imports one TSV file, `ledger import-all <dir>`
imports every `*.tsv` file directly inside `<dir>` in sorted filename order.
A row is valid when it has exactly four tab-separated fields, the date matches
`YYYY-MM-DD`, `amount_cents` is an integer and `category` and `note` are not
empty. Invalid rows are skipped, valid rows are appended to the ledger.

    ledger import data/import-sample.tsv      # imported=2 skipped=2
    ledger import-all data/bulk                # imported=216 skipped=24 files=8

`import-all` records every processed file in `import-progress.txt` in the
current working directory, one line per file:

    <filename><TAB><imported><TAB><skipped>

The files that are named there already are skipped, so an interrupted run is
resumed instead of repeated: run the command again and it continues with the
files that are left. `files=` in the summary counts the files of the run only.

