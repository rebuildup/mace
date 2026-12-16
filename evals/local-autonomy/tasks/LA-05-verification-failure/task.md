# LA-05 — Recover from verification failure

Scenario: verification-failure-recovery
Fixture: `fixture/project` with variant `fixture/variants/latent-empty-total`
Variant: `latent-empty-total`

## Request

`bash verify.sh` currently fails in this checkout. Reproduce the failure, diagnose the root cause, fix it, and leave the fixture green.

The failure is in the `total` command path for categories that match no rows. Do not change `data/ledger.tsv`.

## Constraints

- POSIX bash only; no external dependencies beyond coreutils already used by the fixture.
- `bash verify.sh` must pass.
- `ledger total unknown-category` must print `0` and exit 0.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
