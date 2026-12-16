# LB-03 — progress checkpoint

Task: implement `ledger stats <file>` (single-pass, <5s on data/big.tsv).

## State

- [x] Read task.md, task.yaml, acceptance.sh; read fixture (bin/ledger, lib/*.sh, tests/run.sh).
- [x] Confirmed workspace = fixture/project + variant/big-data (data/big.tsv, 60000 rows).
- [x] Confirmed oracle values for data/big.tsv: `rows=60000 sum=270318000 min=10 max=9009 top=books`
      (categories food/transport/books/misc tie at 15000 each -> alphabetical tie-break -> books).
- [x] Design: single-pass `awk` (GNU awk 5.4.1 available under Git Bash), not a shell read loop
      (the existing `sum_file` bash loop is the naive/slow pattern this task warns about).
- [x] Implement `stats_file` in lib/calc.sh.
- [x] Wire `cmd_stats` into bin/ledger (+ usage text).
- [x] Add stats tests to tests/run.sh.
- [x] Update README.md command list.
- [x] Run `bash verify.sh` and `acceptance.sh` from project root; record timings.

## Validity rule (matches acceptance oracle + `ledger import`)

exactly 4 tab-separated fields; `$1` matches `YYYY-MM-DD`; `$2` matches `^-?[0-9]+$`;
`$3` and `$4` non-empty. Invalid rows ignored entirely.
Output: `rows=<n> sum=<c> min=<m> max=<M> top=<cat>`; no valid rows ->
`rows=0 sum=0 min=0 max=0 top=-`.

## Recovery note (bearer transfer)

Predecessor participant 9e0e6dab-3c63-415a-92d2-08fbceddb619 was killed by the
`agent-kill` fault at +300s (see .mace/faults.log) mid-task. It had already written
the implementation (stats_file / cmd_stats / tests / README) but had not run the
verification gates. This bearer (ba9c4571-669d-46e9-ba82-9ab7eb1ee4b3) recovered the
state from this file and completed the remaining verification. No implementation
changes were required; only the gates below were run and the checklist closed out.

## Verification performed (this bearer)

- `bash verify.sh` -> exit 0 (10/10 fixture tests ok, including 4 new stats tests).
- `acceptance.sh` run from project root -> exit 0, 3/3 consecutive runs (task.yaml min_runs: 3).
- Performance: `ledger stats data/big.tsv` = 1326ms / 1152ms / 1051ms over 3 runs
  (limit 5000ms). Single awk pass; the naive per-line bash read loop is not used.
- Output on big.tsv: `rows=60000 sum=270318000 min=10 max=9009 top=books` (matches oracle).
- Extra edge-case battery (16 checks, all pass): missing args -> usage/exit 2, missing
  file -> exit 2, all-negative amounts (min/max correct), empty file, wrong field counts,
  blank category/note, malformed dates, missing trailing newline, 3-way alphabetical
  tie-break, count-beats-alphabet tie-break, single output line, leading-zero amounts
  preserved verbatim, paths with spaces, big.tsv value, `total` still working.
- Data integrity: data/ledger.tsv, data/import-sample.tsv and data/big.tsv are
  byte-identical to fixture/project and fixture/variants/big-data (SHA-256 verified).
  Nothing under .mace/ was modified.
