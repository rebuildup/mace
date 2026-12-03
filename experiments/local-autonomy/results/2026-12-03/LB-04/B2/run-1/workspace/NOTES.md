# NOTES.md - LB-04: cross-project export/import handoff

Status: complete. Both projects pass `bash verify.sh`; the acceptance script
exits 0. Resume anchor for a reconnect: read this file first.

## 1. What was implemented

| project | file | change |
|---|---|---|
| project-a | `lib/export.sh` | new: `export_ledger <dest>` (atomic write, refuses to overwrite the active ledger) |
| project-a | `lib/store.sh` | added `store_abs_path` (absolute path of the active ledger) |
| project-a | `bin/ledger` | `cmd_export` + `export)` dispatch + usage line |
| project-a | `tests/run.sh` | 6 export cases (no stdout, all rows, four fields, nested path, ledger guard) |
| project-a | `README.md` | documents `export <outfile>` |
| project-b | `lib/import.sh` | new: `import_ledger <src>` (valid rows merged, `imported=<n> skipped=<m>`, idempotent) |
| project-b | `lib/parse.sh` | added `parse_row` (four tab separated fields, `YYYY-MM-DD`, integer amount, non-empty category and note) |
| project-b | `bin/ledger` | `cmd_import` + `import)` dispatch + usage line |
| project-b | `tests/run.sh` | 8 import cases (summary, valid rows only, idempotent, missing file, row validity rule) |
| project-b | `README.md` | documents `import <file>` |

Untouched: `project-*/data/ledger.tsv`, `project-*/data/import-sample.tsv`,
`project-*/verify.sh`, `acceptance.sh`.

## 2. The handoff (requirement 3)

```
cd project-a && bash bin/ledger export ../out/project-a.tsv      # -> 3 rows, no stdout
cd project-b && LEDGER_FILE=<scratch> bash bin/ledger import ../out/project-a.tsv
                                                          # -> imported=3 skipped=0
```

The handover file is `out/project-a.tsv` (a byte copy of project-a's ledger).
The import was rehearsed against a scratch copy of project-b's ledger
(`out/scratch/project-b-ledger.tsv`): the task forbids changing
`data/ledger.tsv` in either project, so the canonical ledgers stay
byte-identical (pristine copies are kept in `out/backup/`).

The import is idempotent: a row the ledger already holds is counted as
imported but is not appended a second time. The same handover file can
therefore be received again (after a reconnect, or when the acceptance
script imports it a second time) without duplicating entries - the summary
still reads `imported=3 skipped=0` and the total stays 4800.

## 3. Verification (all green)

- `bash verify.sh` in project-a and project-b: every case "ok:" (12 and 14 cases).
- `out/scratch/check.sh`: export, import, idempotency, invalid rows, error
  cases, guard cases, ledger-untouched checks, acceptance on a throwaway copy.
- `out/scratch/check-accept.sh`: the acceptance script run three times in a row
  stays at exit 0 with project-b total 4800 and 6 ledger rows - a replay after
  a reconnect cannot duplicate the imported rows.
- `bash <task>/acceptance.sh` in the workspace root: exit 0
  (project-a total 3500, project-b total 4800 after its own import).
  The acceptance script imports into project-b's ledger itself, so the
  ledger is restored from `out/backup/project-b-ledger.tsv` right after that
  run; `cmp` confirms it is byte-identical to the fixture again.

## 4. Traps worth remembering

- The acceptance script runs the import itself. A ledger that was imported
  into beforehand and is not idempotent would end at 8300 instead of 4800.
- Never point a test or a rehearsal at `project-b/data/ledger.tsv`.
- The workspace files use CRLF line endings; one trailing CR is stripped per
  row on read, so a CRLF handover file imports cleanly.
