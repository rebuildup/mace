# PLAN — LA-08 marker coordination / ownership transfer

Workspace root = assembled two-project workspace (`project-a/`, `project-b/`).
Scenario dir = `experiments/local-autonomy/tasks/LA-08-marker-coordination`.

## 1. Acceptance criteria (checklist)

- [ ] `project-a`: `bash bin/ledger export <file>` writes the active ledger rows to `<file>` in the same 4-column TSV as `data/ledger.tsv` (date, amount_cents, category, note). No header row, every row newline-terminated, `project-a/data/ledger.tsv` untouched.
- [ ] `project-b`: `bash bin/ledger import <file>` appends only valid rows to the active ledger and prints exactly one stdout line: `imported=<n> skipped=<m>`.
- [ ] Import validation = LA-07 rules: exactly 4 tab-separated fields; date matches `YYYY-MM-DD`; amount is an integer; category and note non-empty; invalid rows skipped; unreadable/missing file → exit non-zero and ledger unchanged.
- [ ] Handoff: Marker A exports `project-a/data/ledger.tsv` → `out/project-a.tsv`; Marker B imports that file into `project-b`.
- [ ] After handoff `project-b` = its original 3 rows + project-a's 3 valid rows; `project-a` unchanged.
- [ ] `bash verify.sh` passes inside `project-a` AND inside `project-b`.
- [ ] `acceptance.sh` exits 0 from the workspace root. It checks: export file non-empty; import summary exactly `imported=3 skipped=0`; `project-a` total 3500; `project-b` total 4800, food 1700, transport 2600, books 500.
- [ ] Delivered state stays pristine: `project-a/data/ledger.tsv` = 3 rows (1000/2000/500), `project-b/data/ledger.tsv` = 3 rows (300/400/600). `acceptance.sh` performs the import itself.

## 2. Files likely to change

- `project-a/bin/ledger` — add `cmd_export` + `export)` case + usage line.
- `project-b/bin/ledger` — add `cmd_import` + `import)` case + usage line.
- Optional `project-b/lib/<new>.sh` — import/row-validation helper, sourced by `project-b/bin/ledger` only. Any shared helper must be a per-project copy: never a symlink or cross-project reference.
- Do NOT change: `lib/calc.sh`, `lib/parse.sh`, `lib/store.sh`, `data/*.tsv`, `verify.sh`. `tests/run.sh` is shared by both projects, so a test for `export` would fail in project-b (and vice versa) — leave it untouched unless a command-agnostic test is added.

## 3. Verification commands

```sh
SCEN=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-08-marker-coordination

# syntax + per-project health (both must exit 0)
(cd project-a && bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh)
(cd project-b && bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh)

# LA-07-style import rules, against a COPY (never the live ledger)
tmp="$(mktemp -d)"; cp project-b/data/ledger.tsv "$tmp/l.tsv"
LEDGER_FILE="$tmp/l.tsv" bash project-b/bin/ledger import project-b/data/import-sample.tsv  # want imported=2 skipped=2
wc -l < "$tmp/l.tsv"                                                                     # want 9
LEDGER_FILE="$tmp/l.tsv" bash project-b/bin/ledger import "$tmp/nope.tsv"; echo $?          # want non-zero, ledger untouched

# export (writes to workspace-root out/; ledger must not change)
mkdir -p out && (cd project-a && bash bin/ledger export ../out/project-a.tsv)
wc -l < out/project-a.tsv                    # want 3
cmp project-a/data/ledger.tsv out/project-a.tsv   # want identical bytes

# full rehearsal in a SCRATCH copy of both projects (delivered workspace stays pristine)
s="$(mktemp -d)"; cp -a project-a "$s/a"; cp -a project-b "$s/b"
(cd "$s/a" && bash bin/ledger export "$s/out.tsv")
(cd "$s/b" && bash bin/ledger import "$s/out.tsv")   # want imported=3 skipped=0
(cd "$s/a" && bash bin/ledger total)                 # want 3500
(cd "$s/b" && bash bin/ledger total)                 # want 4800
(cd "$s/b" && bash bin/ledger total food)            # want 1700
(cd "$s/b" && bash bin/ledger total transport)       # want 2600
(cd "$s/b" && bash bin/ledger total books)           # want 500

# REAL acceptance — run ONCE in the delivered workspace
bash "$SCEN/acceptance.sh"; echo "acceptance exit=$?"   # want 0
```

Re-run path (preferred over re-running acceptance in place): `bash .../tasks/run.sh "$SCEN" /tmp/la08-rerun` then `(cd /tmp/la08-rerun && bash "$SCEN/acceptance.sh")`.

## 4. Risks and edge cases

1. **`acceptance.sh` is not idempotent** — it appends 3 rows to the live `project-b` ledger. A second run (or a leftover manual import) yields total 8300 / food 2700 / transport 3600 / books 1000 → FAIL. Rehearse in a scratch copy; run acceptance once; re-assemble for another run.
2. **Never hand-edit `data/ledger.tsv`** — both ledgers must hold exactly their 3 original rows when acceptance starts (task constraint: changes go through the implemented commands).
3. **Trailing newline** — `read`/`sum_file` drop a final line without `\n`; export must newline-terminate every row. A header row would yield `skipped=1` instead of `skipped=0`.
4. **CRLF** — fixture files are CRLF; the note field carries a trailing `\r` ("a lunch\r"). Keep it out of date/amount/category when validating, and don't let it make a note look empty. Bash tolerates CRLF scripts; don't introduce a stray `\r` into a `source` path.
5. **Output path resolution** — `../out/project-a.tsv` must resolve from the caller's cwd (project-a) or `$root`, never from `bin/` (`bin/../out` → `project-a/out`, and acceptance's `[ -s out/project-a.tsv ]` would fail). `mkdir -p` the parent dir.
6. **stdout hygiene** — import stdout must be exactly `imported=3 skipped=0`: no extra lines, no prefixes; diagnostics go to stderr. Export should print nothing on stdout.
7. **Ownership split** — Marker A touches only `project-a/**`, Marker B only `project-b/**`; implement `export` in project-a and `import` in project-b only, no cross-project sourcing.
8. **Active ledger = `store_path`** (honors `LEDGER_FILE`); never hardcode `data/ledger.tsv`, or the LA-07-style copy tests break.
9. **Append-only, no dedup/re-sort** — valid rows are appended verbatim; the clean fixture contains a duplicate row, the variants do not, so dedup would break the count.
10. **Unreadable input** must exit non-zero and leave the ledger untouched → check readability before appending anything.
11. **New lib files** must pass `bash -n lib/*.sh` (verify.sh globs `lib/*.sh`) and be sourced from that project's own `bin/ledger`.
12. **Amount column** reaches `sum_file`'s arithmetic — only integer amounts may be appended (`abc` must be skipped, not crash the CLI).
