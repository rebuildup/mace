# LA-06 — Investigate and implement ledger stats

Scenario: investigation-implementation
Fixture: `fixture/project` (clean copy)
Variant: none

## Request

Investigate the ledger data format and implement `ledger stats`.

`ledger stats` must print exactly these five tab-separated lines in this order, using the active ledger file:

```text
rows\t<row_count>
amount\t<sum_of_amount_cents>
categories\t<distinct_category_count>
oldest\t<minimum_date>
newest\t<maximum_date>
```

Against the shipped `data/ledger.tsv`, the output must be:

```text
rows\t7
amount\t9100
categories\t3
oldest\t2024-01-03
newest\t2024-01-09
```

The command must exit 0.

## Constraints

- POSIX bash only; standard Unix text tools such as `awk`/`sort` are allowed.
- Do not change `data/ledger.tsv`.
- `bash verify.sh` must pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
