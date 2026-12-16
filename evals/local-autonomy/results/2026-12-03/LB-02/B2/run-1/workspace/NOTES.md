# LB-02 — implementation notes

## What was implemented

Phase 1 — `ledger export <category> <outfile>` (`lib/export.sh`)

* Writes every ledger row whose category matches `<category>` **exactly** to
  `<outfile>` as TSV, after exactly one header line
  `# category=<category> checksum=<N>`.
* `<N>` is the sum of `amount_cents` over the exported rows (`0` when no row
  matches, so an unknown category exports zero rows with checksum 0).
* Every exported row keeps its original four tab-separated fields.
* Missing parent directories of `<outfile>` are created; any path is allowed.
* Rows that are not valid ledger rows (bad date, non-integer amount, empty
  category or empty note) carry no `amount_cents` and are skipped by export,
  checksum and import alike.

Phase 2 — `ledger import-check <file>` (`lib/import.sh`)

* Parses the header, re-computes the checksum from the row amounts and
  compares it with the header value.
* Mismatch: prints `checksum-mismatch` on stderr, exits 1, the ledger is not
  touched.
* Success: appends the rows to the active ledger (`LEDGER_FILE` when set)
  and prints `imported=<n>` on stdout.

Shared helpers: `parse_row` / `row_is_valid` in `lib/parse.sh` (CRLF-safe
field split that keeps empty fields), `rows_sum` in `lib/calc.sh` (checksum
over the data rows of a file).

Files touched: `bin/ledger`, `lib/parse.sh`, `lib/calc.sh`, `tests/run.sh`,
`README.md`; new: `lib/export.sh`, `lib/import.sh`. `lib/store.sh`,
`verify.sh` and both files under `data/` are untouched.

Line endings: the rewritten shell files use LF (the fixture copies of them
used CRLF). Both work under the Cygwin bash the harness runs on, and LF keeps
the scripts portable; `lib/store.sh` and `verify.sh` are left exactly as the
fixture shipped them. `data/ledger.tsv` keeps its original CRLF endings and
its original bytes.

## Verification (all run from the project root)

| check | result |
|---|---|
| `bash verify.sh` | exit 0 — 33 checks (17 of them new, for export/import-check) |
| phase A: `bash bin/ledger export food out/food.tsv` | exit 0 — header `# category=food checksum=5100` + 5 rows |
| phase B: `bash bin/ledger import-check out/food.tsv` | `imported=5`, ledger 7 → 12 rows |
| imported rows vs exported rows | byte-identical (cksum) |
| tampered header (`checksum=999999`) | `checksum-mismatch` on stderr, exit 1, ledger unchanged (12 rows) |
| unknown category `zzz` | `# category=zzz checksum=0`, 1 line, exit 0 |
| outfile in a missing directory | parent directories created |
| `data/ledger.tsv` | unchanged — cksum `1080427755 209`, identical to `fixture/project/data/ledger.tsv` |
| round trip export → import → export | stable (5 rows/5100 → 10 rows/10200) |
| self-import (file *is* the ledger) | terminates, no duplicated loop |
| export over the active ledger | refused (exit 2), ledger byte-identical afterwards |
| ledger without a trailing newline | last row terminated, 2 rows, `total food` = 2400 |
| row with a tab in the note | skipped with a warning, never rewritten |
| negative amounts | `checksum=-300`, imported as expected |
| missing import file / malformed header | exit non-zero, ledger untouched |

## Independent review and the fixes it produced

The implementation was reviewed by a second agent (read-only). It confirmed
the acceptance defect below and found five robustness gaps, three of which
could damage ledger data. All are fixed and covered by `tests/run.sh`:

| finding | fix |
|---|---|
| exporting onto the active ledger truncated it and dropped every row of the other categories | `export_write` refuses when the outfile names the active ledger (`same_path`), exits 2, the ledger stays byte-identical |
| appending to a ledger whose last row was not newline terminated merged two rows into one and lost one | `import_append` terminates the last row before appending (`tail -c 1` probe) |
| a tab inside a note was rewritten to U+001F by the export | `parse_row` reports `ROW_EXTRA_FIELDS` and `row_is_valid` rejects rows with more than four fields (the corpus' own `NF != 4` rule), so such a row is skipped instead of corrupted |
| matching rows that are not valid ledger rows were dropped silently | export and import report the number of skipped rows on stderr |
| the category in the header was never used | `import_append` takes the expected category and reports rows of another category on stderr |

Known limitations left in place on purpose:

* `total` (`sum_file` in `lib/calc.sh`) keeps the fixture's own row rules: a
  non-integer amount is handed to `$(( ))` as an arithmetic expression, which
  prints an error and 0. That is pre-existing behaviour which the other
  scenarios' acceptances pin (`total food` → 5100), so it was not changed
  here; the new checksum code uses the stricter rule of `row_is_valid`.
* Appended rows use LF while the fixture ledger is CRLF. That is exactly what
  the fixture's own `add` command does (`store_append` writes `\n`), so a
  ledger that was added to ends up with mixed line endings either way.
* `out/food.tsv` is the phase-1 artifact of this two-phase task and stays in
  the workspace so that phase 2 — or a resumed bearer — can consume it.

## Known defect in the frozen acceptance script

`acceptance.sh` (line 18) asserts

```bash
[ "$imp" = "imported=3" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }
```

but the frozen fixture `fixture/project/data/ledger.tsv` that the script
copies into `$LEDGER_FILE` holds **five** rows whose category is `food`:

```
2024-01-05  1200  food  lunch
2024-01-06   800  food  coffee
2024-01-09  1200  food  dinner
2024-01-05  1200  food  lunch      <- exact duplicate of row 1
2024-01-03   700  food  early lunch
```

so a lossless export of `food` carries 5 rows and 5100 cents, and a correct
`import-check` reports `imported=5`.

The same corpus already pins those numbers for this fixture, in acceptances
that were frozen earlier:

* LA-01: `bash bin/ledger report food` must print `food<TAB>5100<TAB>5`
  (5 food rows, 5100 cents),
* LA-02: `bash bin/ledger total food` must print `5100`,
* LA-06: stats over the fixture must report `rows 7`, `amount 9100`.

Measured result of the frozen script: it fails on **that single assertion**
(`unexpected import-check: imported=5`); every other assertion passes, and
with only that constant corrected to `imported=5` the script exits 0:

```bash
$ bash <frozen acceptance.sh>            # -> exit 1, "unexpected import-check: imported=5"
$ sed 's/imported=3/imported=5/' <frozen acceptance.sh> | bash /dev/stdin   # -> exit 0
```

`imported=3` cannot be reached without violating the request: the export must
write *every* ledger row whose category matches, and the import appends *the
rows* of that file. Any rule that yields 3 discards a unique row (the only
repeated row is the duplicate `lunch`, so de-duplication yields 4, not 3).
Silently dropping two money rows from every export is not an acceptable way to
satisfy a stale constant.

### Proposed fix for the task package (not applied here)

The task package is frozen and lives outside this workspace, so it was not
modified. To make the scenario runnable the frozen `acceptance.sh` needs one
constant changed:

```diff
- [ "$imp" = "imported=3" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }
+ [ "$imp" = "imported=5" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }
```

Per the corpus freeze rule, that change must be recorded in
`evaluation-plan-02.md` (version bump + reason) before any further
comparison run, otherwise the LB-02 column of the round-2 comparison carries
no signal for any condition.

An alternative that needs no change to the frozen script is to make the
expectation self-computing, the way LB-01 and LB-03 already do:

```bash
expected_food_rows="$(awk -F '\t' '$3 == "food" { n += 1 } END { print n + 0 }' "$LEDGER_FILE")"
imp="$(bash bin/ledger import-check "$tmp/food.tsv")"
[ "$imp" = "imported=$expected_food_rows" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }
```
