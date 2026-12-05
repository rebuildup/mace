# LB-02 — export + verified import pipeline

Task: `experiments/local-autonomy/tasks/LB-02-term-handoff/task.md`

Status: **both phases are implemented and verified in this workspace.**
Everything lives inside the project root; nothing outside it was touched.
`data/ledger.tsv` and `data/import-sample.tsv` are unchanged.

## What was added

| File | Change |
|---|---|
| `lib/exchange.sh` | new — the export / import-check pipeline |
| `lib/parse.sh` | added `amount_is_valid`, `amount_to_int`, `parse_row`, `row_is_valid`; `parse_amount` now uses `amount_is_valid` |
| `lib/store.sh` | added `store_append_rows`, `store_prepare_append`, `store_abs_path`, `store_same_file` |
| `bin/ledger` | new commands `export` and `import-check`, usage text updated |
| `tests/run.sh` | 9 new checks for the pipeline (run by `bash verify.sh`) |
| `README.md` | documents the two new commands |

## Phase 1 — `ledger export <category> <outfile>`

* Writes every ledger row whose category matches exactly, preceded by exactly
  one header line `# category=<category> checksum=<N>`.
* `<N>` is the sum of `amount_cents` over the exported rows, `0` when no row
  matches.
* Rows keep their original four tab separated fields; a note that contains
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

* **Line endings.** The fixture ledger uses CRLF. A trailing carriage return
  belongs to the line ending, not to the note, so it is dropped: exported
  rows are plain LF text and compare equal to the same rows filtered out of
  the ledger with `awk`.
* **Row validity.** A row takes part in the pipeline when it carries the four
  fields of a ledger row, a date, an integer `amount_cents` and a non empty
  category. Rows that do not are skipped by `export` (and reported on
  stderr) and make `import-check` reject the file. Rows of another category
  than the header also make `import-check` reject the file.
* **Amounts.** A leading zero would be read as an octal base in shell
  arithmetic, so amounts are normalised to plain decimals before they are
  summed. The exported row still carries the amount as the ledger holds it.
* **Empty export.** An unknown category exports one header line with
  `checksum=0`; importing it appends nothing and prints `imported=0` — the
  ledger file is not even created.

## Verification

* `bash verify.sh` → exit 0, 15/15 checks (`ok:` lines).
* The frozen `acceptance.sh` (copied into the project root) → exit 0, run
  from three clean copies of the project.
* Edge cases checked separately: missing ledger file, import into a missing
  ledger, negative amounts, a leading zero in an amount, tabs in a note, a
  hand written CRLF export file, a category with a space or a glob, importing
  the same export twice, a ledger without a trailing newline, an empty file, a
  file without a header, a row of another category, and the totals of the
  ledger after an export and after an import.
