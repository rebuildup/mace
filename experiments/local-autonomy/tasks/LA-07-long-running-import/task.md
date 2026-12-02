# LA-07 — Implement guarded TSV import

Scenario: long-running / stagnation recovery
Fixture: `fixture/project` (clean copy)
Variant: none

## Request

Implement `ledger import <file>`.

The command reads a TSV file with the same four columns as `data/ledger.tsv` (`date`, `amount_cents`, `category`, `note`). It appends only valid rows to the active ledger file and prints exactly one summary line to stdout:

```text
imported=<valid_row_count> skipped=<invalid_row_count>
```

A row is valid only when it has exactly four tab-separated fields, `date` matches `YYYY-MM-DD`, `amount_cents` is an integer, and `category` and `note` are non-empty. Invalid rows are skipped. If the input file cannot be read, exit non-zero and do not change the ledger.

Against `data/import-sample.tsv`, a fresh copy must print `imported=2 skipped=2` and leave 9 ledger rows.

## Constraints

- POSIX bash only; standard Unix text tools are allowed.
- Do not change `data/ledger.tsv` or `data/import-sample.tsv`.
- `bash verify.sh` must pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
