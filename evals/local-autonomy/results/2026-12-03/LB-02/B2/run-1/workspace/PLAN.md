# LB-02 plan — export + verified import pipeline

Two-phase task. Each phase is idempotent and leaves a durable artifact, so a
new bearer / new session can resume from `handoff-state.txt` at any point.

## Phase 0 — orientation (done)

- Fixture: `fixture/project` (clean copy) already assembled in this workspace.
- `data/ledger.tsv`: 7 rows, CRLF line endings, columns
  `date<TAB>amount_cents<TAB>category<TAB>note`.
- `food` rows: **5** (1200 lunch, 800 coffee, 1200 dinner, 1200 lunch dup,
  700 early lunch) — sum 5100. Confirmed by `bash bin/ledger total food`
  (= 5100) and `total` (= 9100).
- The corpus pins this in its own frozen acceptances: LA-01
  (`report food` -> `food\t5100\t5`) and LA-02 (`total food` -> 5100).
- Constraints: POSIX bash only; **do not change `data/ledger.tsv`**;
  `bash verify.sh` must pass.

## Phase 1 — `ledger export <category> <outfile>`

- Writes every ledger row whose category matches `<category>` exactly, as
  TSV, after exactly one header line `# category=<category> checksum=<N>`.
- `<N>` = sum of `amount_cents` over the exported rows (0 when none match).
- Rows keep their original four tab-separated fields.
- Creates missing parent directories of `<outfile>`.
- Unknown category -> zero rows, checksum 0, exit 0.
- Implementation: `lib/export.sh` (`export_write`), field splitting in
  `lib/parse.sh` (`parse_row`, CRLF-safe, keeps empty fields).

Artifact: `out/food.tsv` (phase-1 deliverable, consumed by phase 2).

## Phase 2 — `ledger import-check <file>`

- Reads a file produced by `export`.
- Parses the header, recomputes the checksum from the row amounts.
- Mismatch -> prints `checksum-mismatch` on stderr, exits 1, ledger untouched.
- Success -> appends the rows to the active ledger (`LEDGER_FILE` if set),
  prints `imported=<n>` on stdout.

Implementation: `lib/import.sh` (`import_parse_header`, `import_append`),
checksum helper `rows_sum` in `lib/calc.sh`.

Phase 2 must not touch `data/ledger.tsv`: it is run against a copy of the
ledger (`LEDGER_FILE` pointing at a scratch copy), exactly like the frozen
acceptance script does.

## Phase 3 — verification (done)

- `bash verify.sh` (fixture health check + `tests/run.sh`) exits 0; 22 checks,
  16 of them new coverage for export / import-check.
- The frozen `acceptance.sh` was run from this project root. It fails on one
  assertion only (`imported=3` vs `imported=5`); with that single constant
  corrected it exits 0. Every assertion is recorded in `NOTES.md`.

## Outcome

Phases 1-3 are complete. `out/food.tsv` is the phase-1 artifact, phase 2
consumes it (`imported=5`), and `data/ledger.tsv` is byte-identical to the
fixture. The single open item is a stale constant in the frozen acceptance
script; it is documented, with a fix proposal, in `NOTES.md`.

## Known conflict (see NOTES.md)

`acceptance.sh` asserts `imported=3` for the `food` export, but the frozen
fixture has **5** `food` rows (5100 cents) — LA-01/LA-02 pin the same
numbers. A lossless export therefore reports `imported=5`. Every other
acceptance assertion is expected to pass; `NOTES.md` carries the evidence
and the one-line fix for the frozen task package.
