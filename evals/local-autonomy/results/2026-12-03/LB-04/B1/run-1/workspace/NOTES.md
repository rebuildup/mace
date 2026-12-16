# NOTES.md — LB-04 worker log

One line per step: what changed, command, rc, key output, invariant status.

## Step 1 — baseline
- `bash verify.sh` in project-a + project-b → rc 0 (all "ok:").
- Baseline: project-a `total`=3500 (94 B), project-b `total`=1300 (92 B).
- Snapshot: `out/backup/project-a-ledger.tsv` (94 B), `out/backup/project-b-ledger.tsv` (92 B).

## Step 2 — project-a `export` (IMPLEMENTED)
- Changed `project-a/lib/store.sh`: added `store_export <outfile>` (reads `store_path()`,
  strips one trailing CR per row, writes TSV no-header via temp file in the target dir +
  `mv -f` → atomic; `mkdir -p` of the parent dir; nothing on stdout).
- Changed `project-a/bin/ledger`: added `cmd_export`, `export)` dispatch, usage line
  `export <outfile>`.
- `bash -n project-a/bin/ledger project-a/lib/*.sh` → rc 0.
- `cd project-a && bash bin/ledger export ../out/project-a.tsv` → rc 0, stdout empty,
  `wc -l`=3, fields date/amount_cents/category/note, no header.
- Edge: no arg → rc 2; two args → rc 2; nested out path → parents created, rc 0;
  missing ledger file → rc 1 with stderr message.

## Step 3 — project-b `import` (IMPLEMENTED)
- Changed `project-b/lib/parse.sh`: added `row_valid <line>` — exactly 4 tab-separated
  fields (counted explicitly, so a 5th column is not folded into the note), field 1
  `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` (format only), field 2 `^-?[0-9]+$`, fields 3+4 non-empty;
  one trailing CR stripped before the check.
- Changed `project-b/lib/store.sh`: added `store_append_rows <row>...` (append verbatim).
- Changed `project-b/bin/ledger`: added `cmd_import`, `import)` dispatch, usage line
  `import <file>`. Unreadable input → rc 1, no write; missing arg → rc 2.
- `bash -n project-b/bin/ledger project-b/lib/*.sh` → rc 0.
- Scratch import of `out/project-a.tsv` (LEDGER_FILE=out/scratch/l.tsv) →
  `imported=3 skipped=0`, scratch `total`=4800 (canonical project-b ledger NOT touched).
- Scratch import of `data/import-sample.tsv` → `imported=2 skipped=2`.
- Edge file (12 rows, real tabs) → `imported=2 skipped=10`: 5-column, empty-note,
  empty-category, header, `+5`, `1.5`, ` 12`, `20240301`, 3-column and blank rows all
  skipped; `2024-13-45`/`-250` accepted (format-only date, negative amount allowed).
- Unreadable input → rc 1, stdout empty, ledger byte-identical (cmp OK).

## Step 4 — handoff rehearsal in-workspace
- `out/project-a.tsv` (handoff artifact) + `out/scratch/l.tsv` (scratch ledger only).

## Step 5 — judge on a throwaway copy (VERIFIED)
- `ws=$(mktemp -d); cp -r project-a project-b "$ws/"; (cd "$ws" && bash "$TASK/acceptance.sh")`
  → rc 0 (both verifys pass, export non-empty, `imported=3 skipped=0`, totals 3500/4800).
- Judge copy's project-b ledger = 183 B after the judge's own import (expected: judge
  imports into the canonical ledger); this workspace's ledgers stay pristine.
- INVARIANT (A6) in this workspace after step 5: project-a 94 B / total 3500,
  project-b 92 B / 3 rows / total 1300 — byte-identical to pristine (cmp vs out/backup) OK.

## Step 6 — test cases + README (DONE)
- `project-a/tests/run.sh`: new case — export to `$tmp/handoff/export.tsv` (exercises the
  `mkdir -p` of a missing parent), asserts empty stdout, 3 rows, every row exactly 4 fields,
  and the exported sum equals the source total (catches a header row).
- `project-b/tests/run.sh`: new cases — import of a 4-row file → `imported=2 skipped=2`,
  the valid row is present in the ledger, and importing an unreadable file fails with no stdout.
  Both use `$tmp/…` and the existing `LEDGER_FILE` scratch copy, never `data/ledger.tsv`.
- `project-a/README.md` / `project-b/README.md`: documented `export <outfile>` / `import <file>`.
- `bash verify.sh` in both projects → rc 0, all cases "ok:".

## Final verification (after step 6)
- `bash verify.sh` ×2 → rc 0.
- export → rc 0, `wc -l`=3; scratch import → `imported=3 skipped=0`, scratch total 4800;
  sample import → `imported=2 skipped=2`.
- canonical totals: project-a 3500, project-b 1300.
- Judge on a throwaway copy: `bash "$TASK/acceptance.sh"` → rc 0.
- A6 re-check: project-a 94 B, project-b 92 B, both cmp-identical to `out/backup/` → pristine.
- Guard added: `export` to an existing directory → rc 1 with a stderr message.
- Files changed (nothing else touched — `*/data/*`, `*/verify.sh`, `acceptance.sh` untouched):
  project-a: `bin/ledger`, `lib/store.sh`, `tests/run.sh`, `README.md`;
  project-b: `bin/ledger`, `lib/parse.sh`, `lib/store.sh`, `tests/run.sh`, `README.md`.
