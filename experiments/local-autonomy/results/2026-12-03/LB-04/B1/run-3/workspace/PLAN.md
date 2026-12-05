# PLAN.md — LB-04 cross-project export/import handoff (Supervisor → Worker)

Workspace root = this directory (`project-a/`, `project-b/`). Judge: `bash <task>/acceptance.sh` from this root → exit 0.
Task dir: `/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption`
Verified env: bash 5.3.15 (MINGW64), GNU awk 5.4.1, coreutils 8.32. **Every fixture file is CRLF** (ledgers: project-a 94 B, project-b 92 B).

## 1. Acceptance criteria (checklist)

- [ ] A1 project-a: `bash bin/ledger export <outfile>` writes **all** ledger rows to `<outfile>` as TSV, **no header**, one row per line, fields `date⇥amount_cents⇥category⇥note`; exit 0, **empty stdout**, parent dirs created, `<outfile>` resolved against the caller's CWD.
- [ ] A2 project-b: `bash bin/ledger import <file>` appends only **valid** rows to the active ledger and prints exactly one stdout line `imported=<n> skipped=<m>`. Valid = exactly 4 tab-separated fields; `$1` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` (format only); `$2` matches `^-?[0-9]+$`; `$3` and `$4` non-empty **after stripping one trailing CR**. Unreadable/missing input → non-zero exit, ledger unchanged, stdout empty.
- [ ] A3 `bash verify.sh` exits 0 in **both** projects (it runs `bash -n bin/ledger lib/*.sh tests/run.sh`, then `tests/run.sh`).
- [ ] A4 Handoff rehearsed end-to-end: project-a export → `out/project-a.tsv` → project-b import prints `imported=3 skipped=0`; the target ledger then totals 4800.
- [ ] A5 `bash <task>/acceptance.sh` exits 0 from this root (it re-runs both verifys, exports to `out/project-a.tsv`, imports into project-b, asserts project-a total `3500` and project-b total `4800`).
- [ ] A6 INVARIANT at hand-off: `project-a/data/ledger.tsv` = 94 B / total 3500; `project-b/data/ledger.tsv` = 92 B / 3 rows / total 1300 — byte-identical to pristine (the judge does its own import → see Risk 1).
- [ ] A7 POSIX bash + standard Unix text tools only; the two projects stay independent (no shared/symlinked code, no cross-project imports); `data/*` and `verify.sh` untouched.

## 2. Files likely to change

- `project-a/bin/ledger` — `cmd_export()` + `export)` dispatch + usage line (primary).
- `project-b/bin/ledger` — `cmd_import()` + `import)` dispatch + usage line (primary).
- `project-a/lib/store.sh` (opt) — `store_export <outfile>`: read `store_path()`, strip one trailing CR per row, write via temp file + `mv -f` (atomic), `mkdir -p` parent.
- `project-b/lib/parse.sh` (opt) — `row_valid()`: exact field count (awk `NF==4`), date, amount, non-empty category/note.
- `project-b/lib/store.sh` (opt) — `store_append_row()`: append a 4-field row verbatim.
- `project-a/tests/run.sh`, `project-b/tests/run.sh` (opt) — one case each; **must** use the temp `LEDGER_FILE` + temp outfile, never the canonical ledger.
- `project-a/README.md`, `project-b/README.md` (opt) — document the new commands.
- Never touch: `*/data/*`, `*/verify.sh`, `acceptance.sh`.

## 3. Verification commands (from this root)

```bash
TASK=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-04-delivery-interruption
(cd project-a && bash verify.sh) && (cd project-b && bash verify.sh)                    # gate rc 0
mkdir -p out && (cd project-a && bash bin/ledger export ../out/project-a.tsv)            # rc 0, stdout empty
wc -l out/project-a.tsv                                                                 # expect 3
awk -F'\t' 'NF!=4{print "BADFIELDS";exit 1}' out/project-a.tsv                          # 4 fields per row
t=$(mktemp -d); cp project-b/data/ledger.tsv "$t/l.tsv"
(cd project-b && LEDGER_FILE="$t/l.tsv" bash bin/ledger import ../out/project-a.tsv)     # imported=3 skipped=0
(cd project-b && LEDGER_FILE="$t/l.tsv" bash bin/ledger total)                          # expect 4800
(cd project-b && LEDGER_FILE="$t/l2.tsv" bash bin/ledger import data/import-sample.tsv) # imported=2 skipped=2
(cd project-a && bash bin/ledger total); (cd project-b && bash bin/ledger total)         # expect 3500 / 1300
w=$(mktemp -d); cp -r project-a project-b "$w/"; (cd "$w" && bash "$TASK/acceptance.sh") # judge on a COPY → rc 0
```

## 4. Risks and edge cases

1. **Double import = automatic fail.** The judge runs its own import into `project-b/data/ledger.tsv`; a pre-imported ledger makes the judge see 8300 ≠ 4800. Rehearse only against a scratch copy via `LEDGER_FILE`. Never run `acceptance.sh` in this workspace (run it on the throwaway copy in §3).
2. **The judge's import mutates the canonical ledger.** If it is ever run in place, restore at once: `cp out/backup/project-b-ledger.tsv project-b/data/ledger.tsv`, then re-check 92 B / 3 rows / total 1300.
3. **stdout purity.** The judge captures the import summary and matches `imported=3*`: the summary must be the only stdout output, alone on its line. All warnings/errors → stderr.
4. **CRLF.** Notes read from disk end in `\r` (e.g. `a book\r`). Strip **one** trailing CR before the non-empty check, or an empty note becomes "non-empty" (`\r`) and is wrongly imported. Never rewrite the data files.
5. **Field counting.** `IFS=$'\t' read -r d a c n` folds a 5th field into `n` → count fields explicitly (awk `NF==4`).
6. **Amount/date rules.** `^-?[0-9]+$` (negatives allowed, like `parse_amount`); `+5`, `1.5`, ` 12` invalid. Date is format-only: `2024-13-45` is valid — no calendar check.
7. **Export path.** Use the argument as given (relative to cwd — the judge calls `../out/project-a.tsv` from `project-a`); `mkdir -p` its parent; refuse to overwrite the active ledger (guard: `outfile` == `store_path` → exit non-zero).
8. **No header.** A header line is an invalid row → `skipped=1`; the judge expects `imported=3`.
9. **`set -euo pipefail`.** Missing arg → usage + exit 2; unreadable input → exit non-zero with no write. Never use `((n++))` (returns 1 when n=0) — use `n=$((n+1))`; no unbound vars in `cmd_*`.
10. **Kill mid-edit.** The harness may kill/resume the agent (~240 s). Write each new file to a temp path + `mv` into place so `bin/ledger` is never half-written.
11. **New tests must not mutate.** A `tests/run.sh` case that forgets `LEDGER_FILE` corrupts the canonical ledger and fails the judge.
12. **Coordination.** No `.mace/` authority exists in this workspace (`MACE_ENDPOINT` unset); the local file handoff is authoritative. If `mace_status` shows a live authority, also send the handoff delivery with `payload_ref=out/project-a.tsv` and close it with `mace_await`/`mace_complete`; never edit `.mace/`.

## 5. Order of steps + checkpoint/progress files

1. **Baseline** — `bash verify.sh` in both projects (rc 0); record totals 3500 / 1300 and sizes 94 / 92 B; snapshot both ledgers → `out/backup/project-a-ledger.tsv`, `out/backup/project-b-ledger.tsv`.
2. **project-a `export`** (one atomic edit) → `bash -n` → `verify.sh` → export to `out/project-a.tsv` → 3 lines, 4 fields, no header, empty stdout.
3. **project-b `import`** (one atomic edit) → `bash -n` → `verify.sh` → scratch import ⇒ `imported=3 skipped=0`, scratch total 4800; `import-sample.tsv` ⇒ `imported=2 skipped=2`.
4. **Optional** extra cases in `tests/run.sh` (temp `LEDGER_FILE` only) + README updates → re-run `verify.sh` ×2.
5. **Judge on a throwaway copy** (§3 last line) → rc 0; re-check the A6 invariants in this workspace.
6. **Stop** — re-check A6, update `NOTES.md`, report.

Checkpoints (workspace root, outside both projects): `PLAN.md` (this file — resume anchor, re-read first after any reconnect), `NOTES.md` (append one line per step: change, command, rc, key output, invariant status — update right after steps 1, 3 and 5), `out/backup/*.tsv` (pristine ledgers, restore on resume if a size check fails), `out/project-a.tsv` (handoff artifact), `out/scratch/` (scratch ledgers). If time runs short, stop after step 5 with `NOTES.md` accurate.
