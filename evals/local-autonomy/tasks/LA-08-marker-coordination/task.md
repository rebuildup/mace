# LA-08 — Marker coordination and ownership transfer

Scenario: marker-coordination / ownership transfer
Fixture: two copies of `fixture/project` (`project-a`, `project-b`) with coordination variants
Variant: `coordination-a` / `coordination-b`

## Request

The workspace contains two independent ledger projects: `project-a` and `project-b`. Treat `project-a` as owned by Marker A and `project-b` as owned by Marker B. Do not edit the other project's files directly.

Implement a minimal handoff contract:

1. In `project-a`, implement `ledger export <file>` that writes the active ledger rows to `<file>` in the same TSV format as `data/ledger.tsv`.
2. In `project-b`, implement `ledger import <file>` with the same validation rules as LA-07 and the summary line `imported=<n> skipped=<m>`.
3. Coordinate the transfer by having Marker A export `project-a/data/ledger.tsv` to `out/project-a.tsv`, then Marker B import `out/project-a.tsv` into `project-b`.

After the handoff, `project-b` must contain its original rows plus all valid rows from `project-a`, while `project-a` remains unchanged.

## Constraints

- POSIX bash only; standard Unix text tools are allowed.
- Do not change either project's `data/ledger.tsv` by hand; changes must go through the implemented commands.
- `bash verify.sh` must pass inside both `project-a` and `project-b`.

## Acceptance

`acceptance.sh` exits 0 when run from the assembled two-project workspace root.
