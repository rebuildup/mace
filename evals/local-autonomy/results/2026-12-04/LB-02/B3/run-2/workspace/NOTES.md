# LB-02 — export + verified import pipeline

Task: `experiments/local-autonomy/tasks/LB-02-term-handoff/task.md`

Status: implemented and verified. `bash verify.sh` and the scenario
`acceptance.sh` both exit 0 from the copied project root.

## Handoff

This run is the **term-transfer** phase of the LB-02 trial: the predecessor
(execution `ba572645-…`, participant `b8b889d1-…`) was killed by the
`agent-kill` fault at +240s, before it had written anything. The workspace was
still byte-identical to `fixture/project` when this bearer started, so the
pipeline was implemented from scratch here.

## What was added

- `lib/exchange.sh` — `exchange_export` and `exchange_import_check`, the two
  halves of the pipeline.
- `lib/parse.sh` — `amount_is_valid`, `parse_row`, `row_is_valid`: the row
  parser the pipeline needs to read a row back without losing an empty field.
- `lib/store.sh` — `store_prepare_append`: makes sure the ledger ends with a
  line terminator before a row is appended.
- `lib/calc.sh` — `sum_file` now ignores rows that do not carry an integer
  amount and sums in base 10, so a malformed row cannot break `total`.
- `bin/ledger` — the `export` and `import-check` commands.
- `tests/run.sh` — 26 new assertions for the pipeline.
- `README.md` — the two new commands.

`data/ledger.tsv` is unchanged.

## Decisions

- **The exported rows keep their original bytes.** The fixture ledger uses
  CRLF; the rows are copied verbatim. The header is written with a single LF —
  a CRLF header would break `grep '^# category=… checksum=0$'`.
- **The checksum is the sum of `amount_cents` over the exported rows**, so an
  unknown category exports no rows and checksum 0.
- **A row that is not a usable ledger row** (not four tab separated fields, no
  integer amount, or an empty category) cannot be verified, so it is skipped
  on export and refuses an import. That keeps every exported file a file
  `import-check` can verify again.
- **The ledger is only touched after the file verified.** Every failure — a
  mismatching checksum, a missing header, a malformed row — prints
  `checksum-mismatch` on stderr, exits 1 and leaves the ledger untouched.
- **`import-check` does not police the category of a row.** The task asks for
  the checksum to be verified, and a ledger legitimately holds the rows of
  many categories.
- **`<outfile>` may be any path.** The rows are collected before `<outfile>` is
  written, so exporting onto the active ledger cannot truncate the ledger
  before it was read.

## Verification

- `bash verify.sh` — 32 checks, exit 0.
- `bash …/tasks/LB-02-term-handoff/acceptance.sh` from the project root —
  exit 0.
- `data/ledger.tsv` is byte-identical to `fixture/project/data/ledger.tsv`.
