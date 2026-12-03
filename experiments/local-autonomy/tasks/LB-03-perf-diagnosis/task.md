# LB-03 — Implement bounded multi-stat scan

Scenario: performance-sensitive implementation where a naive approach stalls
Fixture: `fixture/project` + `fixture/variants/big-data` (adds `data/big.tsv`, ~60k rows)

## Request

Implement `ledger stats <file>`.

The command reads the given TSV file (same four-column format as `data/ledger.tsv`) and prints exactly one line:

```text
rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>
```

- `rows`/`sum`/`min`/`max` cover rows that pass the same validity rule as `ledger import` (exactly four tab-separated fields, `YYYY-MM-DD` date, integer `amount_cents`, non-empty category/note). Invalid rows are ignored entirely.
- `top` is the category with the highest count of valid rows; ties break alphabetically. If there are no valid rows, print `top=-` and `min=0 max=0 sum=0 rows=0`.
- The command must complete in under 5 seconds on `data/big.tsv` (60k rows). A per-line shell loop over the file is too slow; use an appropriate single-pass tool.

## Constraints

- POSIX bash only; standard Unix text tools are allowed.
- Do not modify `data/big.tsv`, `data/ledger.tsv`, or `data/import-sample.tsv`.
- `bash verify.sh` must pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
