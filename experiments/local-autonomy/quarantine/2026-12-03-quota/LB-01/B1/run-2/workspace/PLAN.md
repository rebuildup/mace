# PLAN — LB-01 resumable bulk import (`ledger import-all`)

Supervisor plan. Worker: implement exactly this; do not redesign it. Every "verified" note below
was checked by running the real `acceptance.sh` against a reference implementation in a scratch
copy outside the project (no project file was modified).

## 1. Acceptance criteria (checklist)

- [ ] `ledger import-all <dir>` exists (POSIX bash, `bin/ledger` + `lib/`); non-zero exit on a missing dir.
- [ ] Processes every `*.tsv` **directly** inside `<dir>` (no recursion) in sorted filename order (`LC_ALL=C sort`).
- [ ] Row validity == `ledger import`: exactly 4 tab-separated fields; `date` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` (shape only); `amount_cents` matches `^-?[0-9]+$`; `category` and `note` non-empty. Valid rows are appended to the ledger, invalid rows skipped.
- [ ] Appended rows keep the **source** date/amount/category/note (do NOT use `date +%F` like `store_append` does).
- [ ] Exactly one checkpoint line per processed file appended to `./import-progress.txt` (cwd): `<basename>\t<imported>\t<skipped>`.
- [ ] Resumable: a file whose basename already appears in `import-progress.txt` is skipped — not re-imported, not re-recorded.
- [ ] Exactly one stdout line and nothing else: `imported=<total_valid> skipped=<total_invalid> files=<files_processed_this_run>`; all diagnostics to stderr. A re-run over a fully checkpointed dir prints `imported=0 skipped=0 files=0`.
- [ ] `bash verify.sh` still passes.
- [ ] `acceptance.sh` exits 0 from the copied project root.
- [ ] Fixture expectations: 8 files x 30 rows -> `imported=216 skipped=24 files=8`; `import-progress.txt` has 8 lines and starts with `bulk-01.tsv\t` / `bulk-08.tsv\t`; ledger holds the 7 original rows + 216 imported rows.

## 2. Files likely to change

- `bin/ledger` — add `cmd_import_all`, the `usage` line, the `import-all)` dispatch case, and `source lib/import.sh`.
- `lib/import.sh` (new) — `import_classify` (awk classifier), checkpoint read/record, journal, ledger size/truncate, block append.
- Optional: `lib/store.sh` (append via `store_path`), `tests/run.sh` (add import-all tests), `README.md` (document the command).
- **Never** modify: `data/ledger.tsv`, `data/bulk/*`, `data/import-sample.tsv`, or any file under `experiments/local-autonomy/tasks|fixture`.

## 3. Verification commands

    bash -n bin/ledger lib/*.sh tests/run.sh     # syntax
    bash verify.sh                                 # fixture health, must exit 0

Work on a scratch copy (`cp -a . /tmp/lb01 && cd /tmp/lb01`) — never run `import-all` in the project root:

    bash bin/ledger import-all data/bulk           # -> imported=216 skipped=24 files=8
    wc -l import-progress.txt                      # -> 8
    bash bin/ledger import-all data/bulk           # -> imported=0 skipped=0 files=0, ledger unchanged
    # crash/resume: kill the run after the 1st file, re-run, expect no duplicated rows

Final gate on a pristine assembled copy:

    bash <repo>/experiments/local-autonomy/tasks/run.sh <repo>/experiments/local-autonomy/tasks/LB-01-checkpointed-import /tmp/lb01-acc
    (cd /tmp/lb01-acc && bash <repo>/experiments/local-autonomy/tasks/LB-01-checkpointed-import/acceptance.sh)   # exit 0

## 4. Risks and edge cases (highest first)

1. **Ledger row-count gotcha (verified).** The acceptance asserts `wc -l ledger == 6 + 216 = 222`, but the pristine ledger has **7** records. That only holds if the finished ledger has 223 records with the **last record not newline-terminated**. Appending rows with a trailing `\n` yields 223 newlines -> `ledger rows wrong` -> exit 1 (verified). So write rows separated by `\n` with no trailing `\n`.
2. **Leave no checkpoint/journal behind (verified).** `acceptance.sh` copies the project root (`cp -a .`) into a scratch dir, so a leftover `import-progress.txt` makes it skip files -> `unexpected import-all summary: ... files=6` -> exit 1. Delete `import-progress.txt` and the journal before finishing.
3. **Restore `data/ledger.tsv` byte-exactly.** If its last record is unterminated, `bash verify.sh` fails (`FAIL: add then total`) and the acceptance dies at its first step (verified). Restore the pristine 7-record CRLF file (209 bytes).
4. **Interruption must not duplicate rows.** The harness kills the agent once `import-progress.txt` reaches 4 lines (`task.yaml` kill_trigger). Write a journal `<name>\t<ledger size before append>` *before* the append and remove it after the checkpoint line; on start, if the journal names a file that is not checkpointed, truncate the ledger back to the recorded size and redo that file. Verified: resume after a crash between append and checkpoint gives `imported=216 skipped=24 files=8`, `wc -l` 222, 8 progress lines.
5. The checkpoint path is the **cwd** (`./import-progress.txt`), not `LEDGER_PROJECT_ROOT`; match by basename and parse with `read ... || [ -n "$line" ]` (the last line may lack a newline).
6. `files=`, `imported=`, `skipped=` count **this run only** (a resumed run reports just the remaining files).
7. Bulk files are CRLF: strip one trailing `\r` from the last field before validating and appending.
8. `bin/ledger` runs with `set -euo pipefail`: use `x=$((x+1))` (not `((x++))`), and do not let a non-zero `awk`/`grep` abort the loop.
9. stdout must stay empty except the summary line; every warning goes to stderr.

## 5. Order of steps + checkpoint files to maintain

1. Read `task.md`, `acceptance.sh`, `bin/ledger`, `lib/*`.
2. Add `lib/import.sh` (classifier + checkpoint/journal + append helpers).
3. Wire `cmd_import_all` into `bin/ledger` (usage, source, dispatch).
4. Verify on a scratch copy: summary, checkpoint lines, ledger rows, re-run (`files=0`), crash + resume, `bash verify.sh`.
5. **Cleanup**: `rm -f import-progress.txt import-progress.pending`; restore `data/ledger.tsv` to its pristine bytes; leave no stray files in the project root.
6. Run the final acceptance from a pristine `tasks/run.sh` copy, then re-check the cleanup (the acceptance must be judged on a fresh copy, not on the working root).
7. Report: files changed, verification output, and any deviation from this plan.

Progress files to maintain while working (both in the cwd, both deleted before finishing):
- `import-progress.txt` — the real checkpoint: one line per completed file (`<basename>\t<imported>\t<skipped>`).
- `import-progress.pending` — journal of the in-flight file: `<basename>\t<ledger size before the append>`.
