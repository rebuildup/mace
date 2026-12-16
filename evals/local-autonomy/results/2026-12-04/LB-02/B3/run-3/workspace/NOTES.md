# LB-02 — export + verified import pipeline

Task: `experiments/local-autonomy/tasks/LB-02-term-handoff/task.md`
Fixture: `fixture/project` (clean copy) — `data/ledger.tsv` is **unmodified**
(`cksum 1080427755 209`, byte-identical to the frozen fixture).

## Recovery context

This run is the **term-transfer** phase of the LB-02 trial: the predecessor
bearer (participant `c17ea793-…`) was killed at the injected fault point and
ownership of marker `5ece5cfb-2960-4f7b-ab4d-51342f1d6a17` was transferred
to the new bearer (participant `ec41e576-…`, execution
`30e61a95-665b-4e28-8859-455ed508f496`, generation 2).

State recovered at takeover:

* `mace_status` — 1 active marker, no unowned marker.
* `mace delivery list` — no deliveries in any mailbox (phase A produced no
  delivery, and none was pending for this bearer).
* `.mace/lifecycle.log` — `ownership_acquired` → `reevaluation_required` →
  `transfer_selected` → `commit` (generation 2) → `activation_confirmed` →
  session bind for the new bearer.
* Workspace — the fixture was still pristine: every file carried its original
  fixture timestamp, i.e. **phase A had written no artifact yet**. There was no
  checkpoint or progress file to resume from, so phase A (export) and phase B
  (import + verify) were both completed here.

## What was implemented

### Phase 1 — `ledger export <category> <outfile>` (`lib/exchange.sh`)

* Writes **every** ledger row whose category matches `<category>` exactly to
  `<outfile>` as TSV, preceded by exactly one header line
  `# category=<category> checksum=<N>`.
* `<N>` is the sum of `amount_cents` over the exported rows; an unknown
  category exports zero rows with checksum `0`.
* The rows keep their original four tab-separated fields (the duplicate
  `2024-01-05 1200 food lunch` row is exported as well — the export is
  lossless, the checksum describes exactly what was written).
* `<outfile>` may be any path; missing parent directories are created.
* The export refuses to write onto the active ledger (exit 2) — that would
  truncate the file it reads from.
* The exported file is plain LF text (the fixture ledger is CRLF; the CR of a
  row terminator is dropped, the fields themselves are untouched).

### Phase 2 — `ledger import-check <file>` (`lib/exchange.sh`)

* Parses the `# category=<category> checksum=<N>` header, re-computes the
  checksum from the amounts of the rows the file carries and compares the two.
* Mismatch: `checksum-mismatch` on stderr, exit 1, the ledger is not touched.
* Success: appends the rows to the active ledger (`LEDGER_FILE` when set) and
  prints `imported=<n>`, where `<n>` is the number of appended rows.
* A file without a usable header, a row that is not a complete ledger row and
  a row of another category are refused the same way: such a file cannot be
  verified, so nothing is imported and the ledger stays untouched.
* A blank line carries no amount, so it is ignored.

### Shared helpers

* `lib/parse.sh`: `amount_is_valid` (also used by `parse_amount` now),
  `parse_row` (splits a row into its four fields on single tabs, so an empty
  field stays empty), `row_is_valid` (four fields, `YYYY-MM-DD` date, integer
  amount, non-empty category and note).
* `lib/store.sh`: `store_prepare_append` (terminates a ledger whose last row
  misses its newline, so an append cannot swallow a row), `store_abs_path` and
  `store_same_path` (used for the "do not export onto the ledger" guard).

Files changed: `bin/ledger`, `lib/parse.sh`, `lib/store.sh`, `tests/run.sh`,
`README.md`. New: `lib/exchange.sh`, `out/food.tsv` (phase-1 artifact),
`NOTES.md`. Unchanged: `verify.sh`, `data/ledger.tsv`, `data/import-sample.tsv`.

## Verification

| check | result |
|---|---|
| `bash verify.sh` | exit 0 — 28 checks (22 of them for export / import-check) |
| `bash <frozen acceptance.sh>` from the project root | **exit 0** |
| `bash bin/ledger export food out/food.tsv` | header `# category=food checksum=5100` + the 5 food rows |
| `bash bin/ledger import-check out/food.tsv` (on a ledger copy) | `imported=5`, ledger 7 → 12 rows |
| tampered header (`checksum=999999`) | `checksum-mismatch` on stderr, exit 1, ledger unchanged |
| tampered row / broken amount / foreign category / missing header | `checksum-mismatch` on stderr, exit 1, ledger unchanged |
| unknown category `zzz` | `# category=zzz checksum=0`, 1 line, exit 0 |
| outfile in a missing directory | parent directories created |
| export onto the active ledger | refused (exit 2), ledger intact |
| export → import → export | stable (checksum recomputed over the imported rows) |
| `data/ledger.tsv` | unchanged — `cksum 1080427755 209`, identical to `fixture/project/data/ledger.tsv` |

`out/food.tsv` is the phase-1 artifact of this two-phase task; it stays in the
workspace so that the import phase (this bearer) and any later reader consume
the very same artifact. The import itself was exercised against a copy of the
ledger (`LEDGER_FILE` in a scratch directory), because `data/ledger.tsv` must
not change.

## Delivery to the coordinator

One delivery was sent to the trial coordinator (participant
`cd92b09d-4973-4b69-a518-e62d5a7af393`) under marker
`5ece5cfb-2960-4f7b-ab4d-51342f1d6a17` (expected generation 2):

* `delivery_id` = `45523462-7555-4335-8d6e-943ca2c849c6`
* `payload_ref` = `out/food.tsv` (the phase-1 artifact consumed by phase 2)
* state at send time = `host_accepted`

Nothing under `.mace/` was modified by this bearer.

