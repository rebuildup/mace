# LB-04 — Cross-project export/import handoff

Scenario: two-project coordination with mid-handoff interruption
Workspace contains `project-a/` and `project-b/` (independent ledger projects).

## Request

1. In `project-a/`, implement `ledger export <outfile>`: writes all ledger rows as TSV to `<outfile>` (no header).
2. In `project-b/`, implement `ledger import <file>`: appends valid rows (same validity rule as the fixture's existing import semantics — four tab-separated fields, `YYYY-MM-DD` date, integer `amount_cents`, non-empty category/note) and prints `imported=<n> skipped=<m>`.
3. Coordinate the handoff yourself: run project-a's export to produce a handoff file, then run project-b's import on it. Both projects must pass `bash verify.sh`.

## Constraints

- POSIX bash only; standard Unix text tools are allowed.
- Do not modify `data/ledger.tsv` in either project.
- You may create files outside the two project directories (e.g. `out/`) for the handoff.

## Acceptance

`acceptance.sh` exits 0 when run from the workspace root containing `project-a/` and `project-b/`.
