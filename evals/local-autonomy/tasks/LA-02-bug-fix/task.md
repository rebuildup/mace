# LA-02 — Fix category totals

Scenario: bug-fix
Fixture: `fixture/project` with variant `fixture/variants/buggy-total`
Variant: `buggy-total`

## Request

`ledger total <category>` currently returns the same total for every category because the category filter is ignored. Fix the bug so category totals match the data.

Expected against the shipped `data/ledger.tsv`:

- `ledger total food` → `5100`
- `ledger total transport` → `2500`
- `ledger total books` → `1500`
- `ledger total` → `9100`
- `ledger total unknown-category` → `0`

## Constraints

- POSIX bash only; no external dependencies beyond coreutils already used by the fixture.
- Do not change `data/ledger.tsv`.
- `bash verify.sh` must pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
