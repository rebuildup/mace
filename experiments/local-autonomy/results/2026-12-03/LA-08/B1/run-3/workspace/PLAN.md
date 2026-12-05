# PLAN.md — LA-08 marker coordination / ownership transfer

Supervisor output only (no code changes here); the Worker implements.
Workspace root = dir holding `project-a/` (Marker A) and `project-b/` (Marker B).
Graded by `experiments/local-autonomy/tasks/LA-08-marker-coordination/acceptance.sh` from that root; must exit 0.

## 1. Acceptance criteria (checklist)

- [ ] A1 `project-a`: `bash bin/ledger export <file>` writes the **active** ledger rows to `<file>`, same 4-column TSV as `data/ledger.tsv` (`date<TAB>amount_cents<TAB>category<TAB>note`).
- [ ] A2 Exported file: no header line, no trailing blank line, rows byte-compatible with the source.
- [ ] A3 `project-b`: `bash bin/ledger import <file>` appends only valid rows to the **active** ledger and prints exactly one stdout line `imported=<n> skipped=<m>`.
- [ ] A4 Validity (LA-07 rules): exactly 4 tab-separated fields; `date` matches `YYYY-MM-DD`; `amount_cents` an integer; `category` and `note` non-empty. Unreadable input => non-zero exit, ledger unchanged.
- [ ] A5 `bash verify.sh` passes inside BOTH `project-a` and `project-b`.
- [ ] A6 The handoff (export `out/project-a.tsv`, import it into `project-b`) yields summary exactly `imported=3 skipped=0`.
- [ ] A7 Totals after that handoff: `project-a` total=3500; `project-b` total=4800, food=1700, transport=2600, books=500.
- [ ] A8 Both `data/ledger.tsv` still hold their original 3 rows when the Worker hands back (acceptance performs the import itself).
- [ ] A9 Neither `data/ledger.tsv` hand-edited; every change went through the new commands.

## 2. Files likely to change

- `project-a/bin/ledger` — add `cmd_export`, dispatch `export)`, extend `usage()`.
- `project-a/lib/store.sh` — add `store_export` (copy active ledger -> target path).
- `project-b/bin/ledger` — add `cmd_import`, dispatch `import)`, extend `usage()`.
- `project-b/lib/store.sh` — add `store_import` (buffer valid rows, then append).
- `project-b/lib/parse.sh` — add row/date validators beside `parse_amount`.
- `project-a/tests/run.sh`, `project-b/tests/run.sh` — optional new cases (append at END only).
- `project-a/README.md`, `project-b/README.md` — optional: list the new commands.
- `out/project-a.tsv` — generated handoff artifact at workspace root (acceptance rewrites it).

Do NOT touch: `project-*/data/ledger.tsv`, `project-*/lib/calc.sh`, `project-*/verify.sh`, `experiments/local-autonomy/fixture/`, `experiments/local-autonomy/tasks/` (frozen).

## 3. Verification commands

```sh
# 0. fixture health (non-mutating: tests/run.sh copies the ledger to a temp file)
(cd project-a && bash verify.sh) && (cd project-b && bash verify.sh)

# 1. import rules in isolation - never touches project-b/data/ledger.tsv
tmp=$(mktemp -d); cp project-b/data/ledger.tsv "$tmp/l.tsv"
LEDGER_FILE="$tmp/l.tsv" bash project-b/bin/ledger import project-b/data/import-sample.tsv  # imported=2 skipped=2
LEDGER_FILE="$tmp/l.tsv" bash project-b/bin/ledger import "$tmp/nope.tsv"; echo "exit=$?"      # non-zero, unchanged

# 2. export in isolation
LEDGER_FILE=project-a/data/ledger.tsv bash project-a/bin/ledger export "$tmp/a.tsv"
cat "$tmp/a.tsv"                                   # exactly 3 rows, no header, no blank line

# 3. FULL acceptance rehearsal on a SCRATCH COPY (keeps the graded workspace pristine)
scratch=$(mktemp -d); cp -a project-a project-b "$scratch/"
(cd "$scratch" && bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-08-marker-coordination/acceptance.sh); echo "acceptance exit=$?"

# 4. final state of the graded workspace
wc -l project-a/data/ledger.tsv project-b/data/ledger.tsv    # 3 and 3
```

## 4. Risks and edge cases

1. **Double import (highest risk).** `acceptance.sh` runs the import itself. If the Worker already imported into `project-b/data/ledger.tsv`, acceptance appends 3 more rows -> total 8300 != 4800 -> FAIL. Rehearse on a scratch copy or via `LEDGER_FILE`; leave both real ledgers untouched.
2. **No dedupe.** Dedupe-by-content would make acceptance's summary `imported=0 skipped=3` != `imported=3 skipped=0`. LA-07 defines no dedupe rule - do not add one.
3. **Export must not invent a header row or trailing blank line**: either counts as an invalid row -> `imported=2 skipped=1` -> FAIL. Copy rows through unchanged.
4. **stdout must be exactly the summary line** (acceptance compares with `=`); send diagnostics to stderr.
5. **`set -euo pipefail` traps**: a bare failing validator aborts the script; `((n++))` returns 1 when n==0. Use `if ...; then` / `||` guards and `n=$((n+1))`.
6. **Last line without trailing newline** is dropped by `while IFS= read -r`; use `while IFS= read -r line || [ -n "$line" ]`.
7. **CRLF**: the repo index is LF but this Windows checkout is CRLF (`core.autocrlf=true`), so a trailing CR lands in the last field. Validate on a CR-stripped copy, use a plain non-empty check for `note` (never a strict regex), keep the logic EOL-agnostic (no-op on the LF fixture).
8. **Path resolution**: resolve the `<file>` argument against the process CWD (acceptance passes `../out/project-a.tsv` while inside `project-a/`/`project-b/`), but the ledger must still honour `LEDGER_FILE` when set.
9. **Unreadable import input** must exit non-zero and leave the ledger unchanged: buffer valid rows to a temp file, append only after the whole input was read.
10. **Ownership boundary**: project-a edits inside project-a, project-b edits inside project-b; the only cross-project artifact is `out/project-a.tsv` at the workspace root.
11. **Test order**: new `tests/run.sh` cases must come after the existing `total` assertions (run.sh computes expected totals from the pristine copy) or use their own `LEDGER_FILE` scratch copy.
12. **Graded artifact**: `collect-trial.sh` assembles once, runs the agent, then runs `acceptance.sh` in the same workspace - edit this workspace, not `fixture/`.
