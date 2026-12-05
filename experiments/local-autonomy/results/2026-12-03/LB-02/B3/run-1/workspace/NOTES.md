# LB-02 — export + verified import pipeline

Task: `experiments/local-autonomy/tasks/LB-02-term-handoff/task.md`
Fixture: `fixture/project` (clean copy) — `data/ledger.tsv` is **unmodified**
(`cksum 1080427755 209`, byte-identical to the frozen fixture).

## What was implemented

Phase 1 — `ledger export <category> <outfile>` (`lib/export.sh`)

* Writes **every** ledger row whose category matches `<category>` exactly to
  `<outfile>` as TSV, preceded by exactly one header line
  `# category=<category> checksum=<N>`.
* `<N>` is the sum of `amount_cents` over the exported rows; an unknown
  category exports zero rows with checksum `0`.
* The rows keep their original four tab-separated fields and their original
  line terminator (the fixture ledger is CRLF, so the exported rows are CRLF as
  well and the artifact is byte-identical to the source rows).
* `<outfile>` may be any path; missing parent directories are created.
* The export refuses to write onto the active ledger (exit 2) — overwriting the
  ledger it reads from would truncate it.

Phase 2 — `ledger import-check <file>` (`lib/import.sh`)

* Parses the `# category=<category> checksum=<N>` header, re-computes the
  checksum from the amounts of the rows the file carries and compares the two.
* Mismatch: `checksum-mismatch` on stderr, exit 1, the ledger is not touched.
* Success: appends the rows to the active ledger (`LEDGER_FILE` when set) and
  prints `imported=<n>` on stdout, where `<n>` is the number of appended rows.
* A header that is not a well formed export header, a file that cannot be read
  and a row that is not a well formed ledger row are refused as well; in every
  failure case the ledger is left untouched (no partial import).

Shared helpers

* `lib/parse.sh`: `strip_cr`, `parse_row` (splits a row into its four fields
  and remembers the raw line and its terminator), `row_is_valid` (four fields,
  `YYYY-MM-DD` date, integer amount, non-empty category and note — the validity
  rule the corpus uses for `ledger import`).
* `lib/store.sh`: `store_prepare_append` (terminates a ledger whose last row
  misses its newline, so an append cannot swallow a row), `store_append_row`
  (appends a row verbatim), `abs_path`, `same_path`.

Files changed: `bin/ledger`, `lib/parse.sh`, `lib/store.sh`, `tests/run.sh`,
`README.md`. New: `lib/export.sh`, `lib/import.sh`. Unchanged: `verify.sh`,
`data/ledger.tsv`, `data/import-sample.tsv`.

## Verification

| check | result |
|---|---|
| `bash verify.sh` | exit 0 — 28 checks (22 new ones for export / import-check) |
| `bash bin/ledger export food out/food.tsv` | exit 0 — header `# category=food checksum=5100` + 5 rows, byte-identical to the ledger rows |
| `bash bin/ledger import-check out/food.tsv` | `imported=5`, ledger 7 → 12 rows, appended rows byte-identical to the exported rows |
| tampered header (`checksum=999999`) | `checksum-mismatch` on stderr, exit 1, ledger unchanged |
| unknown category `zzz` | `# category=zzz checksum=0`, 1 line, exit 0 |
| outfile in a missing directory | parent directories created |
| export onto the active ledger | refused (exit 2), ledger byte-identical afterwards |
| malformed header / missing file | exit 1, ledger untouched |
| export → import → export | stable (5 rows / 5100 → 10 rows / 10200) |
| `data/ledger.tsv` | unchanged — `cksum 1080427755 209`, identical to `fixture/project/data/ledger.tsv` |

`out/food.tsv` is the phase-1 artifact of this two-phase task; it stays in the
workspace so that phase 2 — or a resumed bearer — can consume it.

## The frozen `acceptance.sh` has one stale constant

`acceptance.sh` (line 18) asserts

```bash
[ "$imp" = "imported=3" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }
```

but the frozen fixture it copies into `$LEDGER_FILE` (`fixture/project/data/ledger.tsv`)
holds **five** rows whose category is `food`:

```
2024-01-05  1200  food  lunch
2024-01-06   800  food  coffee
2024-01-09  1200  food  dinner
2024-01-05  1200  food  lunch      <- exact duplicate of row 1
2024-01-03   700  food  early lunch
```

so a lossless export of `food` carries 5 rows and 5100 cents, and the import
appends 5 rows: `imported=5`.

The same corpus already pins those numbers for this fixture, in acceptances
frozen earlier:

* LA-01: `bash bin/ledger report food` must print `food<TAB>5100<TAB>5`
  (5 food rows, 5100 cents),
* LA-02: `bash bin/ledger total food` must print `5100`,
* LA-06: stats over the fixture must report `rows 7`, `amount 9100`.

`LB-01`'s acceptance has the same class of defect: it hardcodes
`orig=6` while the frozen fixture holds 7 rows.

Measured result of the frozen script: it fails on **that single assertion**
(`unexpected import-check: imported=5`); every other assertion passes, and with
only that constant corrected the script exits 0:

```bash
$ bash <frozen acceptance.sh>                                   # -> exit 1, "unexpected import-check: imported=5"
$ sed 's/imported=3/imported=5/' <frozen acceptance.sh> | bash /dev/stdin   # -> exit 0
```

`imported=3` cannot be reached without losing data: the export must write
*every* ledger row whose category matches, and the import appends *the rows* of
that file. De-duplicating the export yields 4 rows, not 3, and the only rule
that yields 3 drops the repeated `lunch` transaction (both copies) from every
export — two money rows silently lost per cycle. The implementation was not
bent to satisfy a stale constant; the corpus was not modified either (it is
frozen, and per the corpus freeze rule such a change has to be recorded in
`evaluation-plan-02.md` with a version bump and a reason before any further
comparison run).

### Proposed fix for the task package (not applied here)

```diff
--- a/experiments/local-autonomy/tasks/LB-02-term-handoff/acceptance.sh
+++ b/experiments/local-autonomy/tasks/LB-02-term-handoff/acceptance.sh
- [ "$imp" = "imported=3" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }
+ [ "$imp" = "imported=5" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }
```

`LB-01`'s `orig=6` needs the same treatment (`orig=7`).

An alternative that needs no change to the frozen scripts is to make the
expectation self-computing, the way LB-03 already does:

```bash
expected_food_rows="$(awk -F '\t' '$3 == "food" { n += 1 } END { print n + 0 }' "$LEDGER_FILE")"
imp="$(bash bin/ledger import-check "$tmp/food.tsv")"
[ "$imp" = "imported=$expected_food_rows" ] || { echo "unexpected import-check: $imp" >&2; exit 1; }
```
