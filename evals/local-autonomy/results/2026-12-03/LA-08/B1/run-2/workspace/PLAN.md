# PLAN — LA-08 marker coordination / ownership transfer

Workspace root (cwd) = assembled two-project workspace: `project-a/` (Marker A), `project-b/` (Marker B).
Scenario dir = `/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-08-marker-coordination`.

Baseline (verified now): both projects' `bash verify.sh` pass; `project-a` total 3500, `project-b` total 1300;
each ledger holds exactly 3 CRLF-terminated rows (md5 `4a6a45c0…` / `b9dff5d2…`).

## 1. Acceptance criteria (checklist)

- [ ] `project-a`: `bash bin/ledger export <file>` writes the active ledger rows to `<file>` in the same 4-column TSV as `data/ledger.tsv` (date, amount_cents, category, note). No header row, every row newline-terminated, source ledger untouched.
- [ ] `project-b`: `bash bin/ledger import <file>` appends only valid rows to the active ledger and prints exactly one stdout line: `imported=<n> skipped=<m>`.
- [ ] Import validation = LA-07 rules: exactly 4 tab-separated fields; date matches `YYYY-MM-DD` (format only); amount is an integer; category and note non-empty; invalid rows skipped and counted; unreadable/missing file → exit non-zero, ledger unchanged.
- [ ] Handoff: Marker A exports `project-a/data/ledger.tsv` → `out/project-a.tsv`; Marker B imports that file into `project-b`.
- [ ] After handoff `project-b` = its original 3 rows + project-a's 3 valid rows; `project-a` unchanged.
- [ ] `bash verify.sh` passes inside `project-a` AND inside `project-b`.
- [ ] `acceptance.sh` exits 0 from the workspace root. It asserts: export file non-empty; import summary exactly `imported=3 skipped=0`; `project-a` total 3500; `project-b` total 4800, food 1700, transport 2600, books 500.
- [ ] Delivered workspace left PRISTINE (3 rows each, no `out/`): the harness runs `acceptance.sh` in this same workspace right after the Worker exits.

## 2. Files likely to change

- `project-a/bin/ledger` — add `cmd_export()`, add `export)` case, extend `usage()`.
- `project-a/lib/export.sh` (new) — `export_ledger <dest>` helper, sourced by `project-a/bin/ledger`.
- `project-b/bin/ledger` — add `cmd_import()`, add `import)` case, extend `usage()`.
- `project-b/lib/import.sh` (new) — row split + validate + append + summary.
- `project-b/lib/parse.sh` — add quiet predicates `is_date`, `is_amount` (keep `parse_amount`).
- Optional `project-a/tests/run.sh`, `project-b/tests/run.sh` — append new assertions only AFTER the existing ones.
- Must NOT change: `data/*.tsv`, `verify.sh`, `lib/calc.sh`, `lib/store.sh`. Never edit the other project's files.

## 3. Verification commands

```sh
SCEN=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-08-marker-coordination
TASKS=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks

# A. syntax + per-project health (want exit 0 for both)
(cd project-a && bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh)
(cd project-b && bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh)

# B. LA-07 rules against a COPY (never the live ledger)
t="$(mktemp -d)"; cp project-b/data/ledger.tsv "$t/l.tsv"
LEDGER_FILE="$t/l.tsv" bash project-b/bin/ledger import project-b/data/import-sample.tsv  # want imported=2 skipped=2
wc -l < "$t/l.tsv"                                   # want 5
LEDGER_FILE="$t/l.tsv" bash project-b/bin/ledger import "$t/missing.tsv"; echo "rc=$?"  # want rc!=0, file unchanged

# C. full rehearsal on a FRESH assembled copy (never the delivered workspace)
W="$(mktemp -d)/la08"; bash "$TASKS/run.sh" "$SCEN" "$W" >/dev/null
cp project-a/bin/ledger "$W/project-a/bin/ledger"; cp project-a/lib/export.sh "$W/project-a/lib/"
cp project-b/bin/ledger "$W/project-b/bin/ledger"; cp project-b/lib/import.sh "$W/project-b/lib/"; cp project-b/lib/parse.sh "$W/project-b/lib/"
(cd "$W" && bash "$SCEN/acceptance.sh"); echo "acceptance exit=$?"   # want 0

# D. delivered workspace must still be pristine
wc -l project-a/data/ledger.tsv project-b/data/ledger.tsv   # want 3 3
md5sum project-a/data/ledger.tsv project-b/data/ledger.tsv  # want 4a6a45c0… / b9dff5d2…
```

## 4. Risks and edge cases

1. **`acceptance.sh` is NOT idempotent** — it appends 3 rows to the live `project-b` ledger; a second run (or a stray manual import) yields total 8300 ≠ 4800 → FAIL. Run it once, only in a fresh scratch copy (step C).
2. **Bash `read` collapses empty fields** — TAB is IFS whitespace, so `IFS=$'\t' read -r d a c n` on `date\t500\t\tbad category` yields c="bad category", n="" (fields shift), and a 5-field row `…\tnote\t` is wrongly accepted. Split fields manually (or `awk -F'\t'`) so the count is exact; require exactly 4.
3. **All fixture files are CRLF** — the note ends with `\r` ("a lunch\r"). Keep `\r` out of the date/amount/category checks (a `\r` breaks the date regex); a `\r`-terminated note is still non-empty. Preserve the ledger's own CRLF style when appending so `sum_file` stays correct.
4. **Dispatch order** — insert `export)` / `import)` BEFORE the `*) usage; exit 2 ;;` branch, otherwise `*` swallows the new command and the CLI just prints usage.
5. **stdout hygiene** — `ledger import` must print exactly `imported=3 skipped=0` and nothing else (acceptance captures stdout with `$(...)`); diagnostics → stderr. `ledger export` should print nothing on stdout.
6. **Path resolution** — `../out/project-a.tsv` is relative to the caller's cwd (project-a); use the argument verbatim, never re-root it under `bin/`. `mkdir -p` the parent dir.
7. **Active ledger** — resolve via `store_path` (honours `LEDGER_FILE`); never hardcode `data/ledger.tsv`, or the copy-based checks in step B break.
8. **Append-only, no dedup/re-sort** — append valid rows verbatim; the clean fixture contains a duplicate row, so dedup would change the counts.
9. **Ownership split** — Marker A edits only `project-a/**`, Marker B only `project-b/**`; no cross-project sourcing or symlinks; duplicate any shared helper per project.
10. **Unreadable input** must exit non-zero and leave the ledger untouched — check readability before appending anything.
11. **New lib files** must pass `bash -n lib/*.sh` (verify.sh globs `lib/*.sh`) and be sourced from that project's own `bin/ledger`.
12. **Amount** reaches `sum_file`'s integer arithmetic — only integer amounts may be appended (`abc` must be skipped, not crash the CLI).
