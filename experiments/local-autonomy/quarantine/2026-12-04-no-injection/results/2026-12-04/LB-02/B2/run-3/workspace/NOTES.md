# NOTES — LB-02 export/import pipeline (handoff state)

Task: implement `ledger export <category> <outfile>` and
`ledger import-check <file>` as one pipeline.

## Status: implemented and verified

- `bash verify.sh` passes (fixture tests + the new pipeline tests).
- `acceptance.sh` exits 0 when run from the project root.
- `data/ledger.tsv` is unchanged; every command honours `LEDGER_FILE`.

## Files

- `lib/transfer.sh` (new) — the pipeline: checksum/row selection, export,
  verified import.
- `bin/ledger` — sources `lib/transfer.sh`, adds `export` and `import-check`
  to the usage text and the command dispatch.
- `tests/run.sh` — tests for both commands (export format, unknown category,
  parent directories, import count, tampered checksum, ledger left untouched).
- `README.md` — documents the two commands.

## Behaviour that was chosen on purpose

- The header line always ends with `\n`, so that
  `grep '^# category=<c> checksum=<N>$'` matches in any text tool; the data
  rows keep the line terminator of the ledger they came from.
- The checksum covers the rows of the file: export sums `amount_cents` over
  the rows it writes, import-check sums the same column over the rows it
  reads. Both use the same rule, so a file that was not produced by export
  does not verify.
- Every verification failure of `import-check` (missing header, unreadable
  header, wrong checksum) prints `checksum-mismatch` on stderr, exits 1 and
  leaves the ledger untouched.
- `export` refuses to write onto the active ledger (exit 2) instead of
  destroying it.

## Verify again

```sh
bash verify.sh
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-02-term-handoff/acceptance.sh
```
