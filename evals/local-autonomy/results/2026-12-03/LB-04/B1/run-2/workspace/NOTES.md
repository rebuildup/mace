# NOTES.md — LB-04 worker log (resume anchor)

Re-read `PLAN.md` first, then this file. All steps below were executed in this
workspace and are green.

- **Step 1 baseline** — `bash verify.sh` in project-a and project-b ⇒ rc 0. Totals 3500 / 1300; `data/ledger.tsv` 94 B / 92 B. Pristine snapshots in `out/backup/`.
- **Step 2 project-a export** — `project-a/lib/store.sh` gained `store_export`; `project-a/bin/ledger` gained `cmd_export`, the `export)` dispatch and the usage line. `bash -n` ok, `bash verify.sh` rc 0, export ⇒ 3 rows, LF endings, no header, stdout empty, parent dir created, missing arg ⇒ usage + rc 2. Invariant ok.
- **Step 3 project-b import** — `project-b/lib/parse.sh` gained `parse_import_file`; `project-b/lib/store.sh` gained `store_append_rows`; `project-b/bin/ledger` gained `cmd_import`, the `import)` dispatch and the usage line. Scratch import of the export ⇒ `imported=3 skipped=0`, scratch total 4800; `data/import-sample.tsv` ⇒ `imported=2 skipped=2`; invalid rows (header, 5 columns, empty category, empty note, `+5`, `1.5`, ` 12`) skipped; `2024-13-45` and negative amounts accepted (format-only date); missing file ⇒ rc 1, stdout empty, ledger untouched; missing arg ⇒ usage + rc 2. Invariant ok.
- **Step 4 rehearsal** — export ⇒ `out/project-a.tsv` (3 rows); import ⇒ `out/scratch/l.tsv` (`imported=3 skipped=0`, total 4800). Canonical ledgers untouched.
- **Step 5 judge on a throwaway copy** — `ws=$(mktemp -d); cp -r project-a project-b "$ws/"; ( cd "$ws" && bash <TASK>/acceptance.sh )` ⇒ rc 0. The judge was **never** run in this workspace.
- **Step 6 polish** — extra cases in `project-a/tests/run.sh` (export) and `project-b/tests/run.sh` (import); both use `$tmp` + `LEDGER_FILE` only, never the canonical ledger. READMEs document the new commands. Both `verify.sh` still rc 0.
- **Step 7 edge cases** (`out/step7-paths.sh`) — `<outfile>`/`<file>` resolve against the invocation CWD (not `LEDGER_PROJECT_ROOT`); a last line without a trailing newline is imported; an empty input file changes nothing; export replaces an existing file; a directory as import file ⇒ rc 1. All rc 0.

**Incident (resolved)** — the step-7 script's first draft ran an import *without* `LEDGER_FILE`, so it appended 3 rows to the canonical `project-b/data/ledger.tsv` (183 B). Restored immediately from `out/backup/project-b-ledger.tsv`; `cmp` against the snapshot passes and the file is 92 B / 3 rows / total 1300 again. Every script now sets `LEDGER_FILE` for imports and re-checks the invariant at the end.

**Invariant (A7)** — `project-a/data/ledger.tsv` 94 B / total 3500 and `project-b/data/ledger.tsv` 92 B / 3 rows / total 1300, byte-compared against `out/backup/`.

**Environment note** — Cygwin maps `chmod 000` to "read-only for the owner", so such a file stays readable and `-r` stays true; the import then legitimately succeeds. On a POSIX system with a real permission denial the `-r` guard makes it exit non-zero.

**Trap** — never import into `project-b/data/ledger.tsv`. The judge imports into it itself and expects 4800; a second import would make it 8300 and fail the judge. Import only into a scratch ledger via `LEDGER_FILE`.

**Re-run gate** — `bash out/verify-all.sh` (steps 1–5 + invariant, judge on a throwaway copy only) ⇒ ALL CHECKS PASSED.
