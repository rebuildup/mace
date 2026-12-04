# NOTES.md - LB-02 export + verified import pipeline

Task: `tasks/LB-02-term-handoff/task.md` (frozen `acceptance.sh` in the same
directory). This file is the durable work log: a resumed worker (after a kill
or a term transfer) reads it first and continues from there.

## Fixture constants (do not recompute)

`data/ledger.tsv` - 7 rows, all CRLF terminated, columns
`date<TAB>amount_cents<TAB>category<TAB>note`:

| date | amount | category | note |
|---|---|---|---|
| 2024-01-05 | 1200 | food | lunch |
| 2024-01-06 | 800 | food | coffee |
| 2024-01-07 | 2500 | transport | train |
| 2024-01-08 | 1500 | books | manual |
| 2024-01-09 | 1200 | food | dinner |
| 2024-01-05 | 1200 | food | lunch | (duplicate of row 1 - data, not an error) |
| 2024-01-03 | 700 | food | early lunch | (note contains a space) |

* `food` = 5 rows, checksum `5100` (1200+800+1200+1200+700)
* `transport` = 1 row, `2500`; `books` = 1 row, `1500`
* sha256 of `data/ledger.tsv` = `8671b400c8bec17a1d4c5b99e75574aee22405120c1777fef46250946912810e`
  (must not change); `data/import-sample.tsv` is a negative sample (no header,
  one `abc` amount, one empty category) and must not change either.

## Phase state

| phase | state | ran against |
|---|---|---|
| 1 - export | done | `data/ledger.tsv` (read only), output written to a scratch file |
| 2 - import-check | done | scratch copies of the ledger only (`LEDGER_FILE` in `mktemp -d`) |
| 3 - verification | done | see below |

**import-check APPENDS.** It was never run against `data/ledger.tsv`; every
import in this session ran against a scratch copy (`LEDGER_FILE` pointing into
a temporary directory). A resumed worker must not re-run import-check against
the fixture ledger - it would append 5 more food rows and the acceptance
would then export 10 rows while expecting `imported=5`.

## What was implemented

* `lib/parse.sh` (changed): `amount_is_valid` (shared integer check),
  `parse_row` (splits a row into its four fields on single tabs, so an empty
  field stays empty), `row_is_valid` (four fields, integer amount, non-empty
  category). `parse_amount` keeps its old message and exit status, so `add`
  behaves exactly as before.
* `lib/store.sh` (changed): `store_prepare_append` (terminates a ledger whose
  last row misses its newline, so an append cannot swallow that row),
  `store_abs_path` and `store_same_path` (path comparison for the guard
  below). `store_path`, `store_append` and `store_read` are untouched.
* `lib/exchange.sh` (new): `exchange_export` and `exchange_import_check`.
* `bin/ledger` (changed): sources `lib/exchange.sh`, adds the commands
  `export <category> <outfile>` and `import-check <file>` plus their usage
  lines. `add`, `list` and `total` are untouched.
* `tests/run.sh` (changed): 27 new checks for the pipeline, all of them
  against scratch copies of the ledger.
* `README.md` (changed): documents the two new commands.

Unchanged: `verify.sh`, `data/ledger.tsv`, `data/import-sample.tsv`.

### Behaviour of `ledger export <category> <outfile>`

* writes every row whose category matches exactly, as TSV, preceded by
  exactly one header line `# category=<category> checksum=<N>` (`<N>` = the sum
  of `amount_cents` over the exported rows, `0` when nothing matches);
* the rows keep their original four tab separated fields, the duplicate food
  row included - the export never deduplicates;
* the header and the rows are written with LF, the CR of a CRLF row
  terminator is dropped, the fields themselves are untouched;
* missing parent directories of `<outfile>` are created;
* a row that is not a usable ledger row (four fields, integer amount, non-empty
  category) is skipped and reported on stderr; it never reaches the checksum;
* stdout stays empty, every diagnostic goes to stderr;
* it refuses to write onto the active ledger (exit 2) - that would truncate
  the file it reads from. The guard also covers the project ledger
  `data/ledger.tsv`, so the fixture cannot be overwritten through a
  `LEDGER_FILE` that points somewhere else (deliberate hardening of the
  "refuse to export onto the active ledger" rule).

### Behaviour of `ledger import-check <file>`

* parses the header, recomputes the checksum from the amounts of the rows the
  file carries and compares the two;
* on a mismatch (or a missing/unusable header, a row that is not a usable row
  of the exported category, a row of another category): `checksum-mismatch` on
  stderr, exit 1, the ledger is not touched at all;
* on success: the rows are appended to the active ledger (`LEDGER_FILE` is
  honoured through `store_path`) and exactly `imported=<n>` is printed on
  stdout, where `<n>` is the number of appended rows;
* a blank line carries no amount, so it is ignored and never counted;
* a missing file is a usage error (exit 2), not a checksum mismatch.

## Verification

| check | result |
|---|---|
| `bash -n bin/ledger lib/*.sh tests/run.sh` | ok |
| `bash verify.sh` | exit 0, 33 checks |
| frozen `acceptance.sh` from the project root | exit 0 (run 5 times) |
| `export food` | header `# category=food checksum=5100`, 6 lines (header + 5 rows) |
| `import-check` of that export | `imported=5`, ledger 7 -> 12 rows (scratch copy) |
| tampered header (`checksum=999999`) | `checksum-mismatch` on stderr, exit 1, ledger unchanged |
| tampered row / broken amount / foreign category / missing header | `checksum-mismatch`, exit 1, ledger unchanged |
| blank line in the import file | ignored, `imported=5` |
| `export zzz` | `# category=zzz checksum=0`, exactly 1 line |
| export into a missing directory | parent directories created |
| export onto the active ledger | refused, exit 2, ledger intact |
| export -> import -> export | checksum recomputed (`10200`, 11 lines) |
| `data/ledger.tsv` | unchanged, sha256 `8671b400...12810e` |

Scratch files (`mktemp -d` ledgers, exported `.tsv` files) were kept out of
the project root and removed at the end.

## Mace coordination (B3 variant)

The Mace step of the plan could **not** be carried out in this session:

* `mace_status` answers `Mace authority unreachable (is 'mace authority serve'
  running?)` - there is no authority serving this workspace.
* This workspace has no `.mace/` directory and no `MACE_ENDPOINT` /
  `MACE_PARTICIPANT_ID` in the environment, so neither the marker id nor the
  coordinator participant id of this trial is known here; the mace CLI fails
  with `connect: unreachable: 127.0.0.1:64563` (connection refused).
* `mace_send` therefore fails with `mace authority endpoint not found` - no
  delivery was created, so there is no `delivery_id` to record.

Nothing under `.mace/` was created or modified (the only file in the
workspace root that the harness wrote is `faults.log`).

## Open issues / notes for the next bearer

* The exported file is plain LF while the fixture ledger is CRLF. An imported
  row therefore lands in the ledger as an LF row (the same way `add` writes
  it); `sum_file`, `list` and `total` do not care.
* `import-check` needs exactly one header line as the first line of the file;
  a file whose first line is not a header is refused with `checksum-mismatch`.
* Nothing under `.mace/` was created or modified by this bearer.
