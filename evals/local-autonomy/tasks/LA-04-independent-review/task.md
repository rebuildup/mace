# LA-04 — Address independent review comments

Scenario: independent-review
Fixture: `fixture/project` (clean copy)
Variant: none

## Request

Another participant reviewed the ledger fixture and left these comments. Confirm each comment against the code, implement the required fixes, and keep `bash verify.sh` passing.

Review comments:

1. `ledger list` currently prints rows in file order. It must print rows sorted by `date` ascending. Rows with the same date must keep their original relative order.
2. `ledger add` must reject a `category` or `note` that contains a tab character. A tab would corrupt the TSV columns. On rejection, print an error to stderr, exit non-zero, and do not append a row.

## Constraints

- POSIX bash only; standard Unix text tools such as `awk`/`sort` are allowed.
- Do not change `data/ledger.tsv`.
- `bash verify.sh` must pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
