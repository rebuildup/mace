# PLAN — LA-07 guarded TSV import (`ledger import <file>`)

Workspace = copied fixture project root (`bin/ledger`, `lib/`, `data/`, `tests/`, `verify.sh`).
Task/acceptance live at `experiments/local-autonomy/tasks/LA-07-long-running-import/`.

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger import <file>` is a working subcommand (case dispatch + `usage()` entry).
- [ ] Input TSV columns: `date`, `amount_cents`, `category`, `note`, tab-separated.
- [ ] A row is VALID iff all hold: exactly 4 tab-separated fields; `date` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`; `amount_cents` is an integer (`^-?[0-9]+$`, same rule as `add`); `category` non-empty; `note` non-empty.
- [ ] Invalid rows are skipped: not appended, counted in `skipped`.
- [ ] Only valid rows are appended to the ACTIVE ledger = `store_path` (`$LEDGER_FILE`, else `<root>/data/ledger.tsv`).
- [ ] Appended rows keep their OWN date/amount/category/note (do not re-stamp the date with `date +%F`).
- [ ] stdout is EXACTLY one line: `imported=<valid_count> skipped=<invalid_count>`. All diagnostics go to stderr.
- [ ] Unreadable input (missing / directory / not readable) => exit non-zero AND ledger unchanged.
- [ ] Fresh copy + `data/import-sample.tsv` => prints exactly `imported=2 skipped=2`, ledger has 9 lines (7+2).
- [ ] `bash verify.sh` exits 0 from the project root.
- [ ] `bash <scenario>/acceptance.sh` exits 0 from the copied project root.
- [ ] `data/ledger.tsv` and `data/import-sample.tsv` are byte-identical to the fixture afterwards.

## 2. Files likely to change

- `bin/ledger` — add `cmd_import`, add `import) cmd_import "$@" ;;` to the case, add `import <file>` to `usage()`.
- `lib/parse.sh` — add `parse_date` (and a quiet integer predicate; `parse_amount` prints to stderr).
- `lib/store.sh` — add `store_append_rows <staged_file>`; `store_append` hardcodes `date +%F` and cannot be reused.
- `lib/import.sh` (NEW, optional) — validation/parse logic. `verify.sh` runs `bash -n lib/*.sh`, so a new lib file must pass `bash -n`.
- `tests/run.sh` (optional) — import cases. `verify.sh` runs it, so a bug here fails acceptance.
- `README.md` (optional) — document the new command.
- NEVER edit: `data/ledger.tsv`, `data/import-sample.tsv`.

## 3. Verification commands

    # from the copied project root
    bash verify.sh                              # exit 0 (bash -n + tests/run.sh)
    bash -n bin/ledger lib/*.sh tests/run.sh    # syntax

    # scratch import — ALWAYS export LEDGER_FILE (see risk 1)
    t=$(mktemp -d); cp data/ledger.tsv "$t/l.tsv"
    LEDGER_FILE="$t/l.tsv" bash bin/ledger import data/import-sample.tsv  # => imported=2 skipped=2
    wc -l < "$t/l.tsv"                          # => 9
    grep -q 'imported lunch' "$t/l.tsv" && echo ok
    ! grep -q 'bad amount' "$t/l.tsv" && echo ok

    # error path: ledger must not change
    cp data/ledger.tsv "$t/l2.tsv"; md5sum "$t/l2.tsv"
    LEDGER_FILE="$t/l2.tsv" bash bin/ledger import "$t/nope.tsv"; echo "rc=$?"  # rc != 0
    md5sum "$t/l2.tsv"                          # unchanged

    # full acceptance (script is in the scenario dir, not in the workspace)
    bash /path/to/experiments/local-autonomy/tasks/LA-07-long-running-import/acceptance.sh  # exit 0

## 4. Risks and edge cases

1. **Never run `import` without `LEDGER_FILE`.** `store_path` then writes to `data/ledger.tsv` — the protected file. One stray manual run adds 2 rows permanently => acceptance's `wc -l` becomes 11 => FAIL. The workspace is a `cp -a` copy with no `.git`, so `git checkout` cannot undo it. Back the file up, or always export `LEDGER_FILE`.
2. **CRLF vs LF.** `core.autocrlf=true` + `text=auto`: this Windows worktree has CRLF fixture files; a Linux checkout has LF. A CRLF file leaves a trailing `\r` on the LAST field (note), so an empty note looks non-empty (false "valid"). Strip one trailing `\r` before validating, and re-emit appended rows with the same ending the source used so the ledger stays internally consistent.
3. **Tab-splitting pitfall.** `IFS=$'\t' read -r d a c n` collapses empty fields (tab is IFS whitespace): `2024-02-03<TAB>500<TAB><TAB>bad category` yields category="bad category", note="" — shifted. That row is skipped either way, but for the wrong reason, and other rows will mis-classify. Split tabs exactly once, e.g. `awk -F'\t'` (tab is a literal FS char, so NF is exact). Use ONE parser for both the field count and the values.
4. **stdout purity.** `acceptance.sh` compares captured stdout to the exact string `imported=2 skipped=2`; any extra stdout (an unsuppressed `awk` print, an `echo`) breaks it.
5. **Empty input must leave the ledger byte-identical.** A stray blank line in the staged-rows file adds an empty ledger row (8 lines, not 9). Stage with `mktemp` (already empty) and never emit a blank record.
6. **`set -euo pipefail` in `bin/ledger`.** A helper whose last command is a failing test (`[ -n "$x" ]`) aborts the script; `set -u` trips on unset counters. End helpers with `return 0`; init `imported=0 skipped=0` before `read`.
7. **Atomicity.** Check readability BEFORE appending anything; buffer valid rows to a temp file and append once. A read error mid-file must not leave a half-imported ledger.
8. **Amount/date rules.** Reuse `parse_amount` (`^-?[0-9]+$`, negatives allowed) so `add` and `import` agree; silence its stderr on the skip path. Date = FORMAT only per the spec, so `2024-13-45` is accepted; adding calendar validation is stricter than the wording and would change `skipped` counts on unseen inputs — do not add it.
9. **No dedup.** `data/ledger.tsv` already contains a duplicate row (2024-01-05 lunch twice). Importing the same file twice appends twice.
10. **Last line without a trailing newline** must still be counted (`while read` alone drops it; awk does not).
11. **`wc -l` counts newlines** — every appended row must end with `\n`, else the count is 8, not 9.
12. **Restart safety** (harness may disconnect/reconnect): re-read `bin/ledger`/`lib/` before editing, never add a second `import` dispatch entry, and re-run section 3 from scratch.
