# PLAN.md — LB-04: cross-project export/import handoff

Workspace root = this directory (`project-a/`, `project-b/` = same fixture: `bin/ledger` with
`add|list|total`, `lib/{parse,calc,store}.sh`, `data/ledger.tsv`, `verify.sh`, `tests/run.sh`).
Judge = `bash <task>/acceptance.sh` run from this root → exit 0. Bash 5.3 (MINGW64), GNU awk 5.4.1.

## 1. Acceptance criteria (checklist)

- [ ] A1 `project-a`: `bash bin/ledger export <outfile>` writes **all** ledger rows to `<outfile>` as TSV, **no header**, one row per line, field order date/amount_cents/category/note; exit 0, nothing on stdout, parent dirs created.
- [ ] A2 `project-b`: `bash bin/ledger import <file>` appends **valid** rows to the active ledger and prints exactly one stdout line `imported=<n> skipped=<m>`. Valid = exactly 4 tab-separated fields; `$1` =~ `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`; `$2` =~ `^-?[0-9]+$`; `$3` and `$4` non-empty. Unreadable input → exit non-zero, ledger unchanged.
- [ ] A3 `bash verify.sh` passes in BOTH projects (it runs `bash -n bin/ledger lib/*.sh tests/run.sh`, then `tests/run.sh`).
- [ ] A4 Handoff rehearsed end-to-end: project-a export → handoff file → project-b import prints `imported=3 skipped=0`.
- [ ] A5 `bash <task>/acceptance.sh` exits 0 from this root (it re-runs both verifys, exports to `out/project-a.tsv`, imports into project-b, asserts `total` 3500 / 4800).
- [ ] A6 INVARIANT: `project-a/data/ledger.tsv` = 94 B and `project-b/data/ledger.tsv` = 92 B / 3 rows / `total` 1300, byte-identical to pristine when the worker finishes (Risk 1).
- [ ] A7 POSIX bash only, standard Unix text tools only, the two projects stay independent (no shared/symlinked code).

## 2. Files likely to change

- `project-a/bin/ledger` — add `cmd_export()` + `export)` dispatch + usage line (primary).
- `project-b/bin/ledger` — add `cmd_import()` + `import)` dispatch + usage line (primary).
- `project-a/lib/store.sh` (opt) — `store_export()`: ledger path + row copy.
- `project-b/lib/parse.sh` (opt) — `row_valid()`: field count / date / amount / non-empty.
- `project-b/lib/store.sh` (opt) — `store_append_row()`: append a 4-field row verbatim.
- `project-a/tests/run.sh`, `project-b/tests/run.sh` (opt) — one case each; MUST use a temp `LEDGER_FILE` + temp outfile, never the canonical ledger.
- `*/README.md` (opt) — document the new commands. Never touch `*/data/*`, `*/verify.sh`, `acceptance.sh`.

## 3. Verification commands (from this root)

```bash
TASK=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption
(cd project-a && bash verify.sh) && (cd project-b && bash verify.sh)                    # 1 gate
mkdir -p out && (cd project-a && bash bin/ledger export ../out/project-a.tsv)            # 2 export
wc -l out/project-a.tsv                                                                 # 3 expect 3
tmp=$(mktemp -d); cp project-b/data/ledger.tsv "$tmp/l.tsv"
(cd project-b && LEDGER_FILE="$tmp/l.tsv" bash bin/ledger import ../out/project-a.tsv)   # 4 imported=3 skipped=0
(cd project-b && LEDGER_FILE="$tmp/l.tsv" bash bin/ledger total)                        # 5 expect 4800
cp project-b/data/ledger.tsv "$tmp/l2.tsv"
(cd project-b && LEDGER_FILE="$tmp/l2.tsv" bash bin/ledger import data/import-sample.tsv)  # 6 imported=2 skipped=2
(cd project-a && bash bin/ledger total); (cd project-b && bash bin/ledger total)        # 7 expect 3500 / 1300
ws=$(mktemp -d); cp -r project-a project-b "$ws/"; (cd "$ws" && bash "$TASK/acceptance.sh")   # 8 judge → exit 0
```

Line 8 runs the real judge on a **throwaway copy**; never run `acceptance.sh` in this workspace (Risk 1/2).

## 4. Risks and edge cases

1. **Double import = automatic fail.** The judge runs the canonical import itself, so a pre-imported `project-b` ledger makes it see 8300 ≠ 4800. Never import into `project-b/data/ledger.tsv`; rehearse against a scratch copy via `LEDGER_FILE` (A6).
2. **The judge's import mutates the ledger.** If `acceptance.sh` is ever run in this workspace, restore at once: `cp out/backup/project-b-ledger.tsv project-b/data/ledger.tsv`, then re-check 92 B / total 1300.
3. **stdout purity.** The judge captures `$(cd project-b && bash bin/ledger import ...)` and matches `imported=3*`: the summary must be the only stdout output, first and alone. Warnings → stderr.
4. **Field counting.** `IFS=$'\t' read -r d a c n` folds a 5th field into `n`, so a 5-column row would be wrongly accepted — count fields explicitly (awk `NF==4`). Empty trailing field ⇒ invalid.
5. **CRLF.** Workspace files are CRLF: a note read from disk is `"a lunch\r"` — still non-empty ⇒ valid. Strip at most one trailing CR; never rewrite the data files. Bash parses the CRLF fixture scripts fine, but every `case` branch needs its own `;;`.
6. **Amount sign / date.** `^-?[0-9]+$` (negatives allowed, like `parse_amount`); `+5`, `1.5`, ` 12` invalid. Date is format-only: `2024-13-45` is valid — no calendar validation.
7. **Export path.** Resolve `<outfile>` against the invocation CWD (the judge calls `../out/project-a.tsv` from `project-a`) and `mkdir -p` its parent.
8. **No header.** A header line is an invalid row ⇒ `skipped=1`; the judge expects `imported=3`.
9. **`set -euo pipefail`.** Missing argument → usage + exit 2; unreadable input → exit non-zero with no write; no unbound variables.
10. **Kill during edit.** Write a temp file then `mv` it into place so `bin/ledger` is never half-written.
11. **Tests must not mutate.** A new `tests/run.sh` case that forgets `LEDGER_FILE` corrupts the canonical ledger and fails the judge.

## 5. Order of steps + checkpoint/progress files

1. Baseline: `bash verify.sh` in both projects; record totals 3500 / 1300, sizes 94 / 92; snapshot `project-b/data/ledger.tsv` → `out/backup/project-b-ledger.tsv`.
2. Implement project-a `export` (one atomic edit) → `bash -n` + `verify.sh` → export → `wc -l` = 3.
3. Implement project-b `import` (one atomic edit) → `bash -n` + `verify.sh` → scratch import ⇒ `imported=3 skipped=0`, scratch total 4800; sample import ⇒ `imported=2 skipped=2`.
4. Rehearse the handoff in-workspace: export to `out/project-a.tsv`, import into `out/scratch/l.tsv` (never the canonical ledger).
5. Run the judge on a throwaway copy (§3 line 8) → exit 0; re-check the A6 invariants.
6. Optional: extra test cases + README, then re-run steps 1–5. Stop — do not run the judge in this workspace.

Checkpoints (workspace root, outside both projects):
- `PLAN.md` (this file) — resume anchor; re-read first after any reconnect.
- `NOTES.md` — append one line per step: what changed, command, rc, key output, invariant status. Update right after steps 2, 3 and 5 so a resumed worker can tell "implemented" from "verified".
- `out/project-a.tsv` — handoff artifact; `out/scratch/` — scratch ledgers; `out/backup/project-b-ledger.tsv` — pristine 92 B copy. All regenerable.

The harness kills at ~240–300 s and may resume: prefer a working, verified implementation over polish; if time runs short, stop after step 5 with `NOTES.md` accurate.
