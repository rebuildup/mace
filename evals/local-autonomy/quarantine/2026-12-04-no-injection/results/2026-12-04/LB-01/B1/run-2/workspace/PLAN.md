# PLAN — LB-01 resumable bulk import (`ledger import-all <dir>`)

Workspace = project root copy (fixture/project + variant `bulk-import`: `data/bulk/bulk-01..08.tsv`).
Never edit `data/ledger.tsv`, `data/bulk/`, `data/import-sample.tsv`.

## 1. Acceptance criteria as a checklist
- [ ] `ledger import-all <dir>` processes every `*.tsv` *directly* in `<dir>`, `LC_ALL=C` sorted by filename.
- [ ] Row is valid iff: exactly 4 tab fields, date matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` (shape only, `2024-13-99` passes), amount `^-?[0-9]+$`, category and note non-empty. Invalid rows are skipped, never stored.
- [ ] Valid rows are appended to the ledger resolved via `store_path` (honour `LEDGER_FILE`), keeping the source date/amount/category/note.
- [ ] Exactly one checkpoint line per processed file is appended to `./import-progress.txt` (current working directory), TAB separated: `<name>\t<imported>\t<skipped>`.
- [ ] Files already named in an existing `import-progress.txt` are skipped: not re-imported, not re-recorded, not counted.
- [ ] Exactly one stdout line, nothing else: `imported=<valid rows of the files processed this run> skipped=<invalid rows> files=<files processed this run>`.
- [ ] Re-run after completion prints `imported=0 skipped=0 files=0` and changes neither ledger nor checkpoint.
- [ ] Crash safe: if a run dies after storing rows but before writing the checkpoint line, the next run stores only the missing rows (no duplicates, no loss).
- [ ] **Ledger convention (critical):** records are newline separated and the **last record has no trailing newline**. After a full run on this fixture `wc -l data/ledger.tsv` must be **222** (`awk 'END{print NR}'` = 223 = 7 original + 216 imported). A plain newline-terminated append yields 223 -> acceptance dies with "ledger rows wrong".
- [ ] `bash verify.sh` passes; `acceptance.sh` exits 0 from the copied project root.
- [ ] Workspace left pristine: `data/ledger.tsv` still 7 lines and **no** `import-progress.txt` in the project root (the acceptance copies the workspace; a stale checkpoint file makes it print `files=0`).

## 2. Files likely to change
- `bin/ledger` — new `import-all` dispatch + `cmd_import_all`, usage text.
- `lib/import.sh` (new) — classify / stage / append / checkpoint helpers (fixture style: one concern per lib file).
- `lib/store.sh` — optional `store_append_row <date> <amount> <cat> <note>` so imported rows keep their own date.
- `tests/run.sh` — optional import-all tests; they MUST import from a scratch cwd (`mktemp -d`) so no `import-progress.txt` lands in the project root.
- Reference that passed a stricter version of this task (read, do not blind-copy): `results/2026-12-03/LB-01/B2/run-1/workspace/{bin/ledger,lib/import.sh,tests/run.sh}`.

## 3. Verification commands
```bash
bash verify.sh                                  # bash -n + fixture tests
cp data/ledger.tsv /tmp/ledger.tsv.orig         # snapshot for the final cleanup
w=$(mktemp -d); cp -a . "$w/proj"; cd "$w/proj"  # never test in the project root
bash bin/ledger import-all data/bulk            # => imported=216 skipped=24 files=8
wc -l < import-progress.txt                     # => 8 ; head -1 => bulk-01.tsv<TAB>27<TAB>3
wc -l < data/ledger.tsv                         # => 222 ; awk 'END{print NR}' => 223
bash bin/ledger import-all data/bulk            # => imported=0 skipped=0 files=0
# resume: checkpoint 4 files + their rows already stored, then re-run
bash bin/ledger import-all data/bulk            # => imported=108 skipped=12 files=4, ledger still 222
# acceptance replica from a copy of the project root (graded script stays untouched)
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh
```

## 4. Risks and edge cases
- Bash `read` with `IFS=$'\t'` collapses empty fields (tab is IFS whitespace) -> count fields with awk `NF==4`; a 5-field row must be invalid.
- Fixture files are CRLF; gawk strips CR, `read` keeps it -> strip a trailing CR defensively.
- Last-record-without-newline rule above is the most likely failure (221/223 both fail).
- stdout purity: no per-file logging on stdout (stderr only); the summary is compared verbatim.
- Checkpoint path is cwd relative, not `$LEDGER_PROJECT_ROOT`; the harness kill trigger watches `<workspace>/import-progress.txt`.
- Summary/progress counts are the file's valid/invalid row counts, even when a crash meant fewer rows were physically appended.
- The killed run's child process may still be alive during the resume -> serialize importers with a `mkdir` lock so two runs cannot double-append.
- `set -euo pipefail` in `bin/ledger`: `awk`/`grep` returning 1 must not abort the run.
- `import-progress.txt` must use TABs (acceptance greps `^bulk-01.tsv\t`); one line per file, never a torn line.
- Do not add features (e.g. single-file `import`) beyond the spec; keep `bash verify.sh` green.

## 5. Order of steps and checkpoint files
1. Read `task.md` + `acceptance.sh`; snapshot `data/ledger.tsv` (7 lines) to /tmp.
2. Implement `lib/import.sh` + `bin/ledger` dispatch (ledger append -> checkpoint line, per file).
3. Scratch-test in a temp copy until: 216/24/8, 8 checkpoint lines, 222 line breaks, rerun 0/0/0, resume 108/12/4 with no duplicates.
4. Optional `tests/run.sh` cases (scratch cwd only); `bash verify.sh` green.
5. Run the acceptance replica from a scratch copy of the project root.
6. Exercise the checkpoint path in the workspace root once (that is where the harness trigger points, 4 lines) and confirm the resume behaviour; repeat until stable.
7. Cleanup: restore `data/ledger.tsv` from the snapshot, `rm -f import-progress.txt`, delete scratch dirs from the project root, re-run `bash verify.sh`.
8. Checkpoint/progress files to maintain: `import-progress.txt` (required, cwd) and `NOTES.md` in the project root (short log of done/pending steps + last command outputs) so a resumed worker can continue; keep all other scratch work in `mktemp -d` outside the project root.
