# NOTES.md — LB-04 cross-project export/import handoff

Workspace root holds two independent ledger projects, `project-a/` and
`project-b/`. Both are the same POSIX bash fixture; each keeps its own
`data/ledger.tsv`.

## What was implemented

| Project | Command | Files touched |
|---|---|---|
| project-a | `ledger export <outfile>` | `bin/ledger` (dispatch + `cmd_export`), `lib/store.sh` (`store_export`), `tests/run.sh`, `README.md` |
| project-b | `ledger import <file>` | `bin/ledger` (dispatch + `cmd_import`), `lib/parse.sh` (`rows_valid`), `lib/store.sh` (`store_append_rows`), `tests/run.sh`, `README.md` |

- **export** writes every ledger row to `<outfile>` as TSV, no header row. The
  path is resolved against the current working directory, missing parent
  directories are created, rows are copied verbatim, and the file is written
  to a temporary name and moved into place so a half-written export is never
  visible.
- **import** reads a TSV file, appends the valid rows to the ledger and prints
  one summary line `imported=<n> skipped=<m>`. A row is valid when it has
  exactly four tab-separated fields, a `YYYY-MM-DD` date, an integer
  `amount_cents` and a non-empty category and note; invalid rows are skipped
  and an unreadable file exits non-zero without touching the ledger. The same
  validity rule as the fixture's existing import semantics
  (`data/import-sample.tsv` -> `imported=2 skipped=2`).

## Coordination decision: the handoff is idempotent

A handoff that can be interrupted half way must be safe to deliver twice, so
`ledger import` does not append a row that is already in the ledger. A
re-delivered file is still reported as accepted (`imported` counts the valid
rows of the file, matching the fixture's import semantics) but adds no
duplicate row. Without this, re-delivering `out/project-a.tsv` would append
project-a's rows twice and the ledger total would be wrong.

## Handoff actually run

```
$ (cd project-a && bash bin/ledger export ../out/project-a.tsv)     # rc 0, 3 rows
$ (cd project-b && bash bin/ledger import ../out/project-a.tsv)     # imported=3 skipped=0
$ (cd project-a && bash bin/ledger total)                          # 3500
$ (cd project-b && bash bin/ledger total)                          # 4800
```

`out/project-a.tsv` is the handoff artifact (3 rows, TSV, no header);
`out/handoff.sh` re-runs the two steps above and is safe to re-run.

## Verification

- `bash verify.sh` in `project-a/` -> rc 0 (9 cases, 3 new export cases).
- `bash verify.sh` in `project-b/` -> rc 0 (12 cases, 6 new import cases).
  The new cases use a temporary `LEDGER_FILE` copy, never `data/ledger.tsv`.
- Acceptance (`tasks/LB-04-delivery-interruption/acceptance.sh`) -> rc 0 from
  the workspace root; it re-runs both verifies, re-exports, re-delivers the
  handoff and checks the totals. Because the import is idempotent the
  re-delivery changes nothing: project-a stays at 3500, project-b stays at
  4800.

## Data files

`data/ledger.tsv` was not edited by hand in either project. project-a still
holds its 3 original rows (total 3500). project-b holds its 3 original rows
plus the 3 rows delivered by the handoff (total 4800) — those 3 rows were
appended by `ledger import`, which is the command under test.
