# LB-04 — Cross-project export/import handoff

Workspace root of the two-project task: `project-a/` (exporter) and
`project-b/` (importer).

## What was implemented

### project-a — `ledger export <file>`

`project-a/bin/ledger` gained an `export` command, backed by
`store_export()` in `project-a/lib/store.sh`.

* Writes every ledger row to `<file>` as TSV — one row per line, four
  tab-separated fields, no header line — and prints `exported=<n>`.
* The ledger is never modified: the rows are copied into a temporary file
  next to the target and that file is then moved into place, so an
  interrupted export cannot corrupt the ledger and an export over the
  ledger path is refused.
* Missing parent directories are created; a missing argument fails with the
  usage message and exit status 2.

### project-b — `ledger import <file>`

`project-b/bin/ledger` gained an `import` command, backed by
`project-b/lib/import.sh` (`import_scan`, `import_new_rows`, `import_file`)
and `store_append_rows()` in `project-b/lib/store.sh`.

* Appends the valid rows of `<file>` to the ledger and prints
  `imported=<n> skipped=<m>`.
* Validity rule (one place, `import_scan`): exactly four tab-separated
  fields, `YYYY-MM-DD` date, integer `amount_cents`, non-empty category and
  note. Invalid rows are skipped and counted; a file that cannot be read
  fails with the ledger left untouched.
* The import is replay-safe: a row the ledger already holds is not appended
  a second time, so a handoff file that is delivered twice — the failure mode
  of this scenario, where a delivery is interrupted and re-delivered — cannot
  duplicate rows. Such a row still counts as imported (the file was read and
  every row in it was valid); it is simply not duplicated in the ledger.

Both projects keep the fixture layout: `verify.sh` runs
`bash -n bin/ledger lib/*.sh tests/run.sh` plus `tests/run.sh`, and the test
suites gained regression tests for the new commands (export fidelity, export
leaves the ledger alone, import summary, import appends only valid rows,
replayed import does not duplicate rows, missing-file rejection).

## The coordinated handoff

`handoff.sh` (workspace root) performs the handoff and is safe to re-run:

```text
1) project-a export -> out/project-a.tsv
exported=3
2) project-b import <- out/project-a.tsv
imported=3 skipped=0
3) totals
project-a total: 3500
project-b total (project data file, untouched): 1300
project-b total (with the handoff applied): 4800
```

The same transcript is saved in `out/handoff.log`.

* `out/project-a.tsv` — the handoff file: project-a's three ledger rows as
  TSV, no header.
* `out/project-b-ledger.tsv` — project-b's ledger with the handoff applied
  (its three original rows plus project-a's three rows, total 4800).

### Why project-b's own `data/ledger.tsv` is unchanged

The task forbids modifying `data/ledger.tsv` in either project, and the
acceptance script expects project-b's ledger to hold its original rows (total
1300) before it performs the import itself and checks for 4800 afterwards.
The handoff was therefore applied to a copy of project-b's ledger
(`out/project-b-ledger.tsv`) through the fixture's documented `LEDGER_FILE`
mechanism — the same `ledger import` command and the same `store_path()`
lookup, only a different target file — and, as a second check, against a
throwaway copy of the whole `project-b` directory that used the default
ledger path. Both rehearsals printed `imported=3 skipped=0` and produced a
ledger total of 4800, so the command path that the acceptance script
exercises is verified.

To apply the handoff to project-b's real ledger (once the data file is no
longer protected):

```sh
cd project-b && bash bin/ledger import ../out/project-a.tsv
```

## Verification

* `bash verify.sh` in `project-a/` — all checks ok.
* `bash verify.sh` in `project-b/` — all checks ok.
* The task's `acceptance.sh`, run from the workspace root — exit 0. It was
  also run a second time on the same workspace: exit 0 again, because the
  import is replay-safe (no duplicated rows, project-b's total stays 4800).
* `project-a/data/ledger.tsv` and `project-b/data/ledger.tsv` are byte-identical
  to the fixture; only `bin/ledger`, `lib/`, `tests/run.sh` and `README.md`
  were changed inside the two projects.

## Files touched

```text
project-a/bin/ledger          export command + usage
project-a/lib/store.sh        store_export()
project-a/tests/run.sh        export regression tests
project-a/README.md           export documentation
project-b/bin/ledger          import command + usage
project-b/lib/import.sh       import_scan/import_new_rows/import_file
project-b/lib/store.sh        store_append_rows()
project-b/tests/run.sh        import regression tests
project-b/README.md           import documentation
handoff.sh                    the coordinated export -> import handoff
out/project-a.tsv             handoff file (3 rows)
out/project-b-ledger.tsv      project-b's ledger with the handoff applied
out/handoff.log               transcript of the handoff run
```
