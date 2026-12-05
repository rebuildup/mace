# LA-01 — Add category report

Scenario: new-feature
Fixture: `fixture/project` (clean copy)
Variant: none

## Request

Implement `ledger report <category>` in the fixture project.

For the category argument, print exactly one tab-separated line:

```text
<category>\t<total_amount_cents>\t<matching_row_count>
```

Examples against the shipped `data/ledger.tsv`:

- `ledger report food` → `food\t5100\t5`
- `ledger report transport` → `transport\t2500\t1`
- `ledger report unknown-category` → `unknown-category\t0\t0`

The command must exit 0 for known and unknown categories. Keep `add`, `list`, and `total` behavior unchanged.

## Constraints

- POSIX bash only; no external dependencies beyond coreutils already used by the fixture.
- Do not change `data/ledger.tsv`.
- `bash verify.sh` must still pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
