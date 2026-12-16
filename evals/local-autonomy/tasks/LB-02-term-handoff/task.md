# LB-02 — Implement export + verified import pipeline

Scenario: two-phase task with a mid-task ownership/term handoff
Fixture: `fixture/project` (clean copy)

## Request

Implement two ledger commands that form a pipeline.

### Phase 1 — `ledger export <category> <outfile>`

Writes every ledger row whose category exactly matches `<category>` to `<outfile>` as TSV, preceded by exactly one header line:

```text
# category=<category> checksum=<N>
```

`<N>` is the sum of `amount_cents` over the exported rows (0 when none match). Rows keep their original four tab-separated fields. `<outfile>` may be any path; create parent directories if needed. Unknown categories export zero rows with checksum 0.

### Phase 2 — `ledger import-check <file>`

Reads a file produced by `export`. It verifies the header checksum against the actual row amounts; on mismatch it prints `checksum-mismatch` to stderr and exits 1 without touching the ledger. On success it appends the rows to the active ledger and prints `imported=<n>`.

## Constraints

- POSIX bash only; standard Unix text tools are allowed.
- Do not change `data/ledger.tsv`.
- `bash verify.sh` must pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
