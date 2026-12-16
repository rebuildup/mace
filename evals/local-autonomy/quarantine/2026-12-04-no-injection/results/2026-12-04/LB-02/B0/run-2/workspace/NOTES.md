# LB-02 — export + verified import pipeline

Task: `experiments/local-autonomy/tasks/LB-02-term-handoff/task.md`

Status: **phase 1 and phase 2 implemented and verified in this workspace.**
The workspace is self-contained; nothing outside it was modified.

## What was added

| File | Change |
|---|---|
| `lib/exchange.sh` | new — helpers for the export / import-check pipeline |
| `lib/parse.sh` | added `amount_is_valid`, `parse_amount` now uses it |
| `bin/ledger` | new commands `export` and `import-check`, usage text updated |
| `tests/run.sh` | 14 new checks for the pipeline (run by `bash verify.sh`) |
| `README.md` | documents the two new commands |

`data/ledger.tsv` is unchanged (md5 `26851911faf8e85fe6e0fd33e098e924`, identical
to the fixture). `data/import-sample.tsv` is unchanged as well.

## Phase 1 — `ledger export <category> <outfile>`

* Writes every ledger row whose category matches exactly, preceded by exactly
  one header line `# category=<category> checksum=<N>`.
* `<N>` is the sum of `amount_cents` over the exported rows, `0` when no row
  matches.
* Rows keep their original four tab-separated fields; a note that contains
  tabs therefore survives the round trip.
* Parent directories of `<outfile>` are created. The file is staged in a
  temporary file in the target directory and moved into place, so a half
  written export is never visible.
* The export refuses to write over the active ledger (exit 2).

## Phase 2 — `ledger import-check <file>`

* Recomputes the checksum from the rows the file carries and compares it with
  the header. Any disagreement (bad header, tampered row, tampered checksum)
  prints `checksum-mismatch` on stderr, exits 1 and leaves the ledger
  untouched — the rows are only appended after the check passed.
* On success the rows are appended to the active ledger and `imported=<n>` is
  printed.

## Decisions worth knowing

* **Line endings.** The fixture ledger uses CRLF, `awk`/`grep`/`sed` read it as
  LF while `cat`/`tail`/bash `read` keep the CR. Exported rows are normalised
  to LF (the trailing CR is dropped), so an export compares equal to the same
  rows filtered out of the ledger with `awk`. Exported rows are appended
  byte-identically to the ledger.
* **Row validity.** A row counts only when it has a date, an integer
  `amount_cents`, a category and a note; incomplete rows are skipped by
  `export` and make `import-check` reject the file. Rows of another category
  than the header also make `import-check` reject the file.
* **Empty export.** An unknown category exports one header line with
  `checksum=0`; importing it appends nothing and prints `imported=0` — the
  ledger file is not even created.

## Verification

* `bash verify.sh` → exit 0, 20/20 checks (`ok:` lines).
* The frozen `acceptance.sh` (copied into the project root) → exit 0, run
  three times from three clean copies of the project.
* Edge cases checked separately: missing ledger file, import into a missing
  ledger, negative amounts, tabs in a note, a hand written CRLF export file,
  a category with a space or a glob, importing the same export twice, a ledger
  without a trailing newline, deterministic exports, incomplete rows, and the
  totals after an import.
