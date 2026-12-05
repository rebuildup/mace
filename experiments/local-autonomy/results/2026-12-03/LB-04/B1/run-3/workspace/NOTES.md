# NOTES.md — LB-04 cross-project export/import handoff (Worker log)

Plan: `PLAN.md` · Task: `/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption/task.md`
Workspace root: this directory. Judge: `bash <task>/acceptance.sh` from the root → exit 0.

## Step log

**Step 1 — baseline** (rc 0)
- `bash verify.sh` in project-a and project-b → both rc 0 (6 cases each).
- Totals: project-a 3500, project-b 1300. Sizes: 94 B / 92 B. All fixture files are CRLF.
- Pristine snapshots → `out/backup/project-a-ledger.tsv` (sha256 ed3ff297…), `out/backup/project-b-ledger.tsv` (sha256 aa3e1a1b…).
- No `.mace/` authority and `MACE_ENDPOINT` unset → the local file handoff is authoritative (PLAN Risk 12); `mace_status` reports "Mace authority unreachable".

**Resume** — the harness killed the Worker mid-run and restarted it (`faults.log`:
`inject agent-kill (scheduled) … at +241s`, `b1 resume … prev_rc=143`). On resume the run was
re-anchored on this file plus `PLAN.md`, the pristine-ledger check (sha256/size against
`out/backup/`) detected that `project-a/data/ledger.tsv` had been overwritten, the file was
restored from the snapshot and the root cause (deviation 1 below) was fixed. Every source file
was written to a `<name>.new` temp path and moved into place, so no file was ever half written
(PLAN Risk 10).

**Step 2 — project-a `export`** (rc 0)
- `project-a/bin/ledger`: `cmd_export()` + `export)` dispatch + usage line.
- `project-a/lib/store.sh`: `store_export()` (awk strips one trailing CR per row, temp file + `mv -f`, `mkdir -p` parent), `resolve_path()` and `same_path()` for the "never overwrite the active ledger" guard.
- `bash -n` on every changed file → ok. `bash verify.sh` → rc 0.
- Export to `out/project-a.tsv` → rc 0, stdout empty, 3 lines, 4 fields per row, no header, CR count 0 (91 B).

**Step 3 — project-b `import`** (rc 0)
- `project-b/bin/ledger`: `cmd_import()` + `import)` dispatch + usage line.
- `project-b/lib/parse.sh`: `parse_import_rows()` — awk based validation (exact 4 tab fields, `YYYY-MM-DD` format only, `^-?[0-9]+$` amount, non-empty category/note after stripping one trailing CR).
- `project-b/lib/store.sh`: `store_append_rows()` — appends the validated rows.
- `bash -n` → ok. `bash verify.sh` → rc 0.
- Scratch import of `out/project-a.tsv` (via `LEDGER_FILE`, never the canonical ledger) → `imported=3 skipped=0`, scratch total 4800.
- Scratch import of `data/import-sample.tsv` → `imported=2 skipped=2` (matches PLAN §3).

**Step 4 — tests + docs** (rc 0)
- `project-a/tests/run.sh`: 5 new cases (export succeeds with empty stdout, every row with 4 fields, content matches the ledger, no header, refuses to overwrite the active ledger).
- `project-b/tests/run.sh`: 4 new cases (import summary, only valid rows appended, missing file rejected, failed import leaves the ledger unchanged).
- Both suites use scratch files only (`LEDGER_FILE` + `mktemp` dir); the canonical ledgers are never written.
- `project-a/README.md`, `project-b/README.md`: documented the new commands.

**Step 5 — judge on a throwaway copy** (rc 0)
- `cp -r project-a project-b "$w/"` then `bash "$TASK/acceptance.sh"` inside the copy → rc 0 (run twice on fresh copies, rc 0 both times). Copy totals after the judge: project-a 3500, project-b 4800.
- `out/scratch/edge-cases.sh` → 15 groups, all ok (guard, unreadable input, usage errors, nested parent dir, empty/invalid/CRLF/no-trailing-newline sources, export idempotency).
- `out/scratch/rehearse.sh` → rehearsal rc 0.

**Step 6 — invariants / stop** (rc 0)
- project-a `data/ledger.tsv`: 94 B, 3 rows, total 3500, byte-identical to `out/backup/project-a-ledger.tsv`.
- project-b `data/ledger.tsv`: 92 B, 3 rows, total 1300, byte-identical to `out/backup/project-b-ledger.tsv`.
- `*/data/*` and `*/verify.sh` untouched (sha256 unchanged from baseline). No symlinks, no cross-project references, no shared code.

## Deviations / findings for the Supervisor

1. **The export guard needed a correction (found and fixed during verification).** The first
   implementation of `resolve_path()` applied the Windows drive prefix *before* the relative
   path was made absolute, so `export data/ledger.tsv` normalised to `/C:/…/data/ledger.tsv`
   while the ledger normalised to `C:/…/data/ledger.tsv` → the guard did not fire and the
   canonical ledger was overwritten (94 B → 91 B). The file was restored from
   `out/backup/project-a-ledger.tsv` (sha256 matches the baseline again) and the guard was
   fixed: the path is made absolute first, the drive prefix is extracted afterwards, and the
   guard additionally uses bash's `-ef` (same file) test. Verified by
   `out/scratch/edge-cases.sh` cases 1–3 against a copy of project-a.
2. **PLAN §3 last line and Risk 1 are consistent with what was done:** `acceptance.sh` was only
   ever run on a throwaway copy, never in this workspace, because the judge imports into
   `project-b/data/ledger.tsv` and a second run in place would see 8300 instead of 4800. The
   workspace is therefore left with the pristine project-b ledger (92 B / 1300) so the judge
   sees 1300 + 3500 = 4800.
3. **`pwd` vs `pwd -P` in this MINGW build:** `pwd` prints `C:/…` while `pwd -P` prints
   `/tmp/…`. `resolve_path()` therefore normalises the textually resolved paths instead of
   relying on `pwd -P`, so both spellings compare consistently.
4. **Row normalisation:** the export writes LF terminated rows (one trailing CR removed) and the
   import appends the validated rows with their CR removed, so the handoff file is a plain TSV.
   The canonical ledgers keep their original CRLF bytes (they are never rewritten).
5. **Mace coordination:** no authority is running (`mace_status`: unreachable, `MACE_ENDPOINT`
   unset, no `.mace/` directory), so no delivery/completion message was sent — the local file
   handoff (`out/project-a.tsv`) is the authoritative hand-off artefact.

## Reproduce

```bash
(cd project-a && bash verify.sh) && (cd project-b && bash verify.sh)   # gate
bash out/scratch/edge-cases.sh                                        # edge cases
bash out/scratch/rehearse.sh                                          # judge on a copy + invariants
```
