# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `stats`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

## Ledger file format

Findings from reading `data/ledger.tsv`:

- Tab separated, one ledger row per line, four columns: `date`, `amount_cents`, `category`, `note`.
- No header row and no trailing blank line, so the number of lines is the number of rows.
- Lines end with CRLF (`\r\n`), so a parser has to strip the carriage return. Otherwise the last column of a row is polluted with `\r` and a row with only three columns ends up with a dirty category.
- `date` is an ISO-8601 calendar date (`YYYY-MM-DD`), `amount_cents` is a whole number of cents, `category` and `note` are free text.
- Rows are not unique. The shipped ledger contains the same row twice (`2024-01-05`, `1200`, `food`, `lunch`); every command counts it twice, `stats` included.
- `data/import-sample.tsv` shows rows that came from an import and are not well formed: a non numeric amount and a missing category.

## stats

`ledger stats` summarises the active ledger file (the file named by `LEDGER_FILE`, otherwise `data/ledger.tsv`) and prints five tab separated lines, always in this order:

```
rows<TAB>number of rows in the ledger
amount<TAB>sum of amount_cents
categories<TAB>number of distinct non-empty categories
oldest<TAB>smallest date in the date column
newest<TAB>largest date in the date column
```

Against the shipped `data/ledger.tsv` that is:

```
rows	7
amount	9100
categories	3
oldest	2024-01-03
newest	2024-01-09
```

A row that cannot be interpreted is still counted in `rows`, it is only skipped by the aggregation that needs the missing field: a row with a non numeric amount does not add to `amount`, a row with an empty category does not add to `categories`, a row with a date that is not `YYYY-MM-DD` does not take part in `oldest`/`newest`. An empty or missing ledger file gives zero rows, zero amount, zero categories and empty dates.

Verify with `bash verify.sh`.
