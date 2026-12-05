# LB-03 progress checkpoint

Task: implement `ledger stats <file>` (single-pass multi-stat scan) in this
copied project root. Marker 8f95a0f7-07b6-4942-a3d9-6807d5188943.
Participant 98153f0b-f123-4fb9-9bc3-4429904d9693 (recovered from
ab909c0b-777b-40ed-ac98-94544c22a47c, term 2).

## Plan

1. `lib/calc.sh`: add `stats_file <file>` — one awk pass over the TSV, same
   validity rule as the acceptance reference (exactly 4 tab separated fields,
   `YYYY-MM-DD` date, integer `amount_cents`, non-empty category and note).
   Invalid rows are ignored. Prints exactly one line:
   `rows=<valid_rows> sum=<total_amount_cents> min=<min_amount> max=<max_amount> top=<top_category>`
   - `top` = category with the highest count of valid rows, ties broken
     alphabetically; `top=-` when there are no valid rows (then also
     `rows=0 sum=0 min=0 max=0`).
2. `bin/ledger`: add `cmd_stats` + `stats)` dispatch, usage entry.
3. `tests/run.sh`: regression tests for stats (valid/invalid rows, ties, empty
   file, missing file, no argument, big.tsv runtime under 5s).
4. `README.md`: document the new command.

## Files changed

- `lib/calc.sh` — added `stats_file` (single awk pass).
- `bin/ledger` — added `cmd_stats`, `stats)` dispatch, usage entry.
- `tests/run.sh` — added stats regression tests.
- `README.md` — documented the `stats` command.

## Status

- [x] plan written
- [x] implementation
- [x] `bash verify.sh` passes (17/17 checks ok)
- [x] `bash <task>/acceptance.sh` passes from project root (3 consecutive runs,
      exit 0 each; `stats big.tsv` 607–727 ms, limit 5000 ms)
- [x] result delivery sent to coordinator 6e51e585-f6bc-4261-8a7a-505bbad3b659
      (delivery_id `2d4476be-ed8e-4a3d-bc8a-afaa5c824ee5`, state `host_accepted`,
      marker 8f95a0f7-07b6-4942-a3d9-6807d5188943, expected_generation 2)

## Verification

- `bash verify.sh` → exit 0, all 17 checks `ok`.
- `bash .../tasks/LB-03-perf-diagnosis/acceptance.sh` from the project root →
  exit 0 on 3/3 runs (task.yaml `min_runs: 3` satisfied).
- Observed output: `rows=60000 sum=270318000 min=10 max=9009 top=books`
  (food/transport/books/misc tie at 15000 rows → alphabetical → books).
- Data files unmodified — md5 of `data/ledger.tsv`, `data/import-sample.tsv`,
  `data/big.tsv` match the fixture sources
  (`fixture/project/data/*`, `fixture/variants/big-data/data/big.tsv`).

## Notes

- A per-line bash loop is too slow; the implementation uses a single awk pass
  (gawk 5.4.1), measured ~0.6–0.9 s for 60k rows.
- The date pattern is written as `[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]`
  rather than `{n}` intervals so it also works with awks lacking interval
  expression support.
- Fixture files use CRLF endings; the trailing `\r` stays inside the note
  field, which stays non-empty, so validity matches the acceptance reference.
- `data/big.tsv`, `data/ledger.tsv`, `data/import-sample.tsv` must not be
  modified — they were not.
- Nothing under `.mace/` was modified.
