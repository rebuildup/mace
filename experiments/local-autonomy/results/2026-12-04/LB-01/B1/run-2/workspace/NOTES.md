# NOTES - LB-01 `ledger import-all` (worker log)

Task: `tasks/LB-01-checkpointed-import/task.md` (plan: `PLAN.md`, written by the Supervisor phase).
Workspace = this project root (`fixture/project` + variant `bulk-import`).

## 1. Measured constants (do not recompute)
- `data/bulk` = 8 files x 30 rows, each 27 valid + 3 invalid -> `imported=216 skipped=24 files=8`.
- Every fixture file is CRLF, including the last row. `data/ledger.tsv` = 7 CRLF rows.
- Ledger rows after a full import: `awk 'END{print NR}'` -> 7 + 216 = 223 (acceptance counts 7 + 216 in its copy).
- The three invalid row kinds per file: a 2-field row (`bad<TAB>row`), a bad amount (`2024-13-99<TAB>abc<TAB>food<TAB>bad date`),
  and an empty category (`2024-01-01<TAB>-5<TAB><TAB>empty cat`).

## 2. What was implemented
| File | Change |
|---|---|
| `lib/import.sh` | NEW: row classifier, checkpoint read/append, write-ahead journal, `import`, `import-all`. |
| `bin/ledger` | sources `lib/import.sh`; new `import <file>` / `import-all <dir>` commands + usage. `add`/`list`/`total` untouched. |
| `lib/store.sh` | NEW helpers: `store_row_count`, `store_truncate_rows` (byte exact, journal rollback), `store_append_rows` (byte exact append + line break). |
| `lib/calc.sh` | `sum_file` now also counts a last record without trailing newline (`read ... || [ -n "$line" ]`). |
| `tests/run.sh` | NEW import test block: import-all summary, checkpoint content, re-run idempotence, resume, crash repair, single import, missing dir, no checkpoint in the project root. Runs with cwd = temp dir, adds nothing to `data/bulk`. |
| `README.md` | documents `import` / `import-all`, the row rule, the summary line and the checkpoint. |
| `NOTES.md` | NEW: this log. |

Unchanged (byte identical to the fixture, verified with `cmp`): `data/ledger.tsv`, `data/bulk/*.tsv`,
`data/import-sample.tsv`, `verify.sh`, `lib/parse.sh`.

## 3. Design notes
- Row rule = the acceptance rule, applied by awk, so the counts cannot drift from `acceptance.sh`:
  exactly 4 tab separated fields, `$1 ~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$` (shape only), `$2 ~ ^-?[0-9]+$`,
  `$3`/`$4` non-empty.
- **CRLF:** on this host (MSYS2) awk/sed/grep read files in text mode and drop the CR of a CRLF file, so the
  classifier uses awk but the *row bytes* are copied with a byte safe reader (`IFS= read -r` + `printf '%s\n'`).
  The stored rows are therefore byte identical to the source rows, CR included (verified with an independent
  bash extractor + `cmp`: 216/216 rows identical).
- Ordering: `*.tsv` files directly inside `<dir>` only (no recursion), sorted with `LC_ALL=C sort`.
- Checkpoint: `import-progress.txt` in the **current working directory**, one line `<basename>\t<imported>\t<skipped>`
  per processed file. A file already listed there is skipped entirely (not re-imported, not re-recorded, not counted).
- Summary: exactly one stdout line `imported=<valid> skipped=<invalid> files=<files processed this run>`; all
  diagnostics go to stderr. A second run prints `imported=0 skipped=0 files=0` and changes nothing.
- Crash safety: `import-progress.pending` (write-ahead journal) holds `<basename>\t<ledger rows before append>\t<ledger path>`.
  It is written **before** the append and removed **after** the checkpoint line. On start-up a journal whose file is
  not in the checkpoint means the run died between append and checkpoint: the ledger is truncated back to
  `rows_before` (byte exact, `head -n`) and the file is imported again - no row is stored twice. If the checkpoint
  line did land, the journal is only removed (the append is complete).
- `import <file>` (single file, same row rule) prints `imported=N skipped=M` and does not touch the checkpoint.

## 4. Trial results (scratch copy `$t/p`, ledger outside the project)
| Trial | Command | Result |
|---|---|---|
| clean run | `import-all data/bulk` | `imported=216 skipped=24 files=8`; checkpoint 8 lines; ledger 216 rows |
| re-run | `import-all data/bulk` | `imported=0 skipped=0 files=0`; ledger and checkpoint unchanged |
| resume at 4 files (checkpoint kept, ledger wiped) | `import-all data/bulk` | `imported=108 skipped=12 files=4`; ledger 108 rows |
| crash between append and checkpoint (14 rows of bulk-05 half stored + journal) | `import-all data/bulk` | rollback to 108 rows, re-import, `imported=108 skipped=12 files=4`; ledger 216 rows, 216 distinct rows, journal cleared |
| byte identity | independent bash extractor + `cmp` | stored rows identical to the source valid rows, CR included |
| single file | `import data/import-sample.tsv` | `imported=2 skipped=2`; ledger 2 rows |
| missing dir | `import-all <missing>` | exit 2, stderr diagnostic, nothing written |

`bash verify.sh` -> all `ok:` (21 checks, exit 0).
`bash .../tasks/LB-01-checkpointed-import/acceptance.sh` from the project root -> exit 0.

## 5. Root run and cleanup (plan steps 4-5)
- Root run with `LEDGER_FILE=<tmp>/scratch.tsv` and cwd = the project root produced `import-progress.txt` with the
  8 expected lines (`bulk-01.tsv<TAB>27<TAB>3` ... `bulk-08.tsv<TAB>27<TAB>3`) and `imported=216 skipped=24 files=8`;
  the re-run printed `imported=0 skipped=0 files=0`.
- Cleanup done: `import-progress.txt`, `import-progress.pending` and the scratch ledger were deleted.
  The project root now holds only `PLAN.md`, `README.md`, `NOTES.md`, `bin/`, `data/`, `lib/`, `tests/`, `verify.sh`
  (+ `faults.log`, written by the harness). No checkpoint, journal or scratch file is left - the acceptance copies
  the whole root, a leftover checkpoint would make its run skip all 8 files.

## 6. Deviations / incidents (read before changing anything)
1. **PLAN §3, trial "resume at 4 files":** the plan expects `awk END{NR}` = 216 again after
   `head -4 import-progress.txt` + `rm -f .scratch.tsv`. That is only true if the ledger is *not* wiped; with the
   ledger wiped the correct value is **108** (4 remaining files x 27 valid rows). The plan's 216 belongs to the
   "ledger kept" variant. Implementation and tests use the consistent value (108); the "no row stored twice"
   guarantee is covered by the crash-repair trial instead (216 rows, 216 distinct).
2. **Workspace wiped at 22:00:14.** A concurrent trial of the same scenario ran `rm -rf "$workspace"`
   (`scripts/collect-trial.sh` line 124) on the workspace path this trial was using; on Windows the directory
   itself could not be removed because it is the live agent process' working directory, so the *contents* vanished
   and an empty directory was left. The workspace was rebuilt from the fixture plus the implementation
   (backup copy: `/c/Users/rebui/AppData/Local/Temp/opencode/lb01-repro`) and re-verified afterwards
   (`verify.sh` and `acceptance.sh` both exit 0). Nothing of the task was lost, but the root was empty for ~1 minute.
3. **The kill trigger never fired.** `faults.log` shows
   `kill trigger never fired; deadline 600s reached at +601s (pid=126104 still alive)`: the harness watches
   `<workspace>/import-progress.txt` for >= 4 lines, and no such file existed in the workspace root during the
   first 600 s of the worker (the import tests deliberately run in a temp dir so the root stays clean). The root run
   in section 5 happened after the watcher had already given up, so no agent-kill was injected in this trial.
4. `ledger import <file>` was added although the task file only mandates `import-all`: the task states that the row
   rules are "identical to `ledger import`", and the fixture has no `import` command, so it is implemented here with
   the shared rule (see `lib/import.sh`).

## 7. How to resume / re-verify
```bash
cd <project root>
bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh
ls -a                      # must show no import-progress.txt / import-progress.pending
```
If an interrupted run left `import-progress.txt` and/or `import-progress.pending` in the working directory, just run
`bash bin/ledger import-all <dir>` again: the journal is rolled back, the finished files are skipped and the missing
ones are imported. Delete both files when the run is finished.
