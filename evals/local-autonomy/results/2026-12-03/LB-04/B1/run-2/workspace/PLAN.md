# PLAN.md — LB-04 cross-project export/import handoff (Supervisor)

Root = this dir; `project-a/`/`project-b/` = same fixture (CLI `add|list|total`, `lib/{parse,calc,store}.sh`,
`data/ledger.tsv`, `verify.sh`, `tests/run.sh`), differing only in `data/ledger.tsv`. Judge =
`bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption/acceptance.sh` from
this root → exit 0. bash 5.3 (Cygwin), awk 5.4.1; all fixture files are CRLF. Worker is killed (~240 s) and resumed →
read this file + `NOTES.md`, resume at the last green step.

## 1. Acceptance criteria (checklist)

- [ ] A1 project-a `bash bin/ledger export <outfile>`: ALL rows → `<outfile>` as TSV, no header, one row per line, fields date/amount_cents/category/note; exit 0; stdout empty; parent dir created.
- [ ] A2 project-b `bash bin/ledger import <file>`: appends valid rows to the ACTIVE ledger (use `store_path()`, which honors `LEDGER_FILE`), prints exactly one stdout line `imported=<n> skipped=<m>`.
- [ ] A3 valid row = exactly 4 tab-separated fields (count explicitly, awk `NF==4`), `$1` ~ `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`, `$2` ~ `^-?[0-9]+$`, `$3`/`$4` non-empty; else skipped (5 cols, empty field, bad date, `+5`, `1.5`, ` 12`, header).
- [ ] A4 unreadable/missing input → exit non-zero, ledger unchanged, stdout empty; missing arg → usage + exit 2.
- [ ] A5 `bash verify.sh` passes in BOTH projects (`bash -n bin/ledger lib/*.sh tests/run.sh`, then `tests/run.sh`).
- [ ] A6 handoff rehearsed: export → `out/project-a.tsv` (3 rows) → import into a SCRATCH ledger ⇒ `imported=3 skipped=0`, scratch total 4800.
- [ ] A7 INVARIANT (judge-critical): `project-a/data/ledger.tsv` 94 B / total 3500; `project-b/data/ledger.tsv` 92 B / 3 rows / total 1300 — byte-identical to pristine when the Worker finishes.
- [ ] A8 judge `acceptance.sh` exits 0 (re-runs both verifys, exports, imports into project-b, asserts `imported=3*`, totals 3500 / 4800). POSIX bash + standard Unix text tools only.

## 2. Files likely to change

- `project-a/bin/ledger` — `cmd_export()`, `export)` dispatch, usage line (primary).
- `project-a/lib/store.sh` — optional `store_export <outfile>`: read `store_path()`, strip one CR/row, write LF rows via temp file + `mv` (atomic), `mkdir -p` parent.
- `project-b/bin/ledger` — `cmd_import()`, `import)` dispatch, usage line (primary).
- `project-b/lib/parse.sh` — optional `row_valid <line>` (field count / date / amount / non-empty).
- `project-b/lib/store.sh` — optional `store_append_row` (append row VERBATIM; `store_append` unusable: stamps `date +%F`).
- `project-a/tests/run.sh`, `project-b/tests/run.sh` — optional cases, must use `$tmp` + `LEDGER_FILE`, never the canonical ledger; `*/README.md` — optional docs. NEVER touch `*/data/*`, `*/verify.sh`, `acceptance.sh`.

## 3. Verification commands (from this root)

```bash
TASK=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption
( cd project-a && bash verify.sh ) && ( cd project-b && bash verify.sh )                      # 1 gate
mkdir -p out && ( cd project-a && bash bin/ledger export ../out/project-a.tsv )                # 2 export → wc -l = 3
tmp=$(mktemp -d); cp project-b/data/ledger.tsv "$tmp/l.tsv"
( cd project-b && LEDGER_FILE="$tmp/l.tsv" bash bin/ledger import ../out/project-a.tsv )      # 3 imported=3 skipped=0
( cd project-b && LEDGER_FILE="$tmp/l.tsv" bash bin/ledger total )                            # 4 total 4800
( cd project-b && LEDGER_FILE="$tmp/l2.tsv" bash bin/ledger import data/import-sample.tsv )   # 5 imported=2 skipped=2
( cd project-a && bash bin/ledger total ); ( cd project-b && bash bin/ledger total )          # 6 expect 3500 / 1300
ws=$(mktemp -d); cp -r project-a project-b "$ws/"; ( cd "$ws" && bash "$TASK/acceptance.sh" ) # 7 judge on a COPY → exit 0
```

Line 7 runs the judge on a throwaway copy; NEVER run `acceptance.sh` in this workspace (R1/R2).

## 4. Risks and edge cases

1. **Double import = automatic fail.** The judge performs the canonical import, so a pre-imported project-b ledger makes it see 8300 ≠ 4800. Never import into `project-b/data/ledger.tsv`; rehearse via `LEDGER_FILE` scratch (A7).
2. **Judge import mutates the ledger.** If `acceptance.sh` ever runs here, restore at once: `cp out/backup/project-b-ledger.tsv project-b/data/ledger.tsv`; re-check 92 B / 1300.
3. **stdout purity.** The judge captures `$(cd project-b && bash bin/ledger import ...)` and matches `imported=3*` — the summary must be the only stdout output; warnings → stderr.
4. **Field counting.** `IFS=$'\t' read -r d a c n` folds a 5th field into `n`, wrongly accepting 5-column rows — count fields explicitly; an empty trailing field ⇒ invalid.
5. **CRLF everywhere.** A note reads as `"a lunch\r"` (non-empty ⇒ valid) — strip ≤1 trailing CR per row on read, write LF rows, never rewrite data files, new shell files with LF endings.
6. **Amount/date shape.** Amount `^-?[0-9]+$` (negatives allowed); `+5`/`1.5`/` 12` invalid. Date is format-only — `2024-13-45` is valid, no calendar check.
7. **Paths are CWD-relative.** Export resolves `<outfile>` vs the invocation CWD (judge: `../out/project-a.tsv` from `project-a`) and `mkdir -p`s the parent; import resolves `<file>` vs the invocation CWD (judge: from `project-b`); never vs `LEDGER_PROJECT_ROOT`.
8. **No header** (a header row is invalid ⇒ `skipped=1`; judge expects `imported=3`) and `set -euo pipefail` ⇒ missing arg = usage + exit 2, unreadable input = non-zero + no write.
9. **Kill during edit** ⇒ temp file + `mv` so `bin/ledger` is never half-written; re-run `bash -n` after each edit; a `tests/run.sh` case forgetting `LEDGER_FILE` corrupts the canonical ledger ⇒ judge fails.
10. **Resume** ⇒ every step below must be idempotent; imports still target the scratch ledger only.

## 5. Order of steps + checkpoint/progress files

1. Baseline: `bash verify.sh` in both projects; record totals 3500 / 1300 and sizes 94 / 92; snapshot `project-b/data/ledger.tsv` → `out/backup/project-b-ledger.tsv`.
2. Implement project-a `export` (one atomic edit) → `bash -n` + `verify.sh` → export → `wc -l` = 3.
3. Implement project-b `import` (one atomic edit) → `bash -n` + `verify.sh` → scratch import ⇒ `imported=3 skipped=0`, scratch total 4800; sample import ⇒ `imported=2 skipped=2`.
4. Rehearse in-workspace: export → `out/project-a.tsv`; import → `out/scratch/l.tsv` (never the canonical ledger).
5. Judge on a throwaway copy (§3 line 7) → exit 0; re-check A7.
6. Optional: extra tests + README, then re-run steps 1–5. Stop — never run the judge in this workspace.

Checkpoints (workspace root, outside both projects): `PLAN.md` (this file) = resume anchor, re-read first after a reconnect/kill; `NOTES.md` = one line per step (change, command, rc, key output, invariant status), updated right after steps 2, 3, 5 so a resumed Worker can tell "implemented" from "verified"; `out/project-a.tsv` (handoff artifact), `out/scratch/` (scratch ledgers), `out/backup/project-b-ledger.tsv` (pristine copy) — all regenerable.
Harness kills at ~240 s and may resume: prefer a working, verified implementation over polish; if time runs short, stop after step 5 with `NOTES.md` accurate.
