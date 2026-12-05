# PLAN — LB-02 export + verified import pipeline

Project root = this directory (clean copy of `fixture/project`). Task = `tasks/LB-02-term-handoff/task.md`.

## 1. Acceptance criteria (checklist)

- [ ] `bash verify.sh` passes from the project root (syntax check + `tests/run.sh`).
- [ ] `bash bin/ledger export <category> <outfile>` writes **exactly one** first line
      `# category=<category> checksum=<N>`, then one line per matching row with the original 4
      tab-separated fields verbatim (field 2 = amount_cents, field 3 = category).
- [ ] `<N>` = sum of `amount_cents` over exported rows; `0` when no row matches.
- [ ] Parent directories of `<outfile>` are created when missing.
- [ ] Unknown category → header `# category=zzz checksum=0` and exactly **1** line (`wc -l` = 1, so a trailing newline is required).
- [ ] Category match is exact; duplicate rows are kept (food → 5 rows, checksum 5100).
- [ ] `bash bin/ledger import-check <file>` recomputes the checksum from the actual rows; on
      mismatch it prints `checksum-mismatch` to **stderr**, exits 1, leaves the ledger untouched.
- [ ] On success it appends all rows to the active ledger (`LEDGER_FILE` if set, else
      `data/ledger.tsv`) and prints exactly `imported=<n>` on stdout (nothing else on stdout).
- [ ] A tampered-checksum file is rejected with a non-zero exit, and `data/ledger.tsv` stays byte-identical to the fixture baseline.
- [ ] `bash <task>/acceptance.sh` exits 0 when run from the copied project root.

## 2. Files likely to change

- `bin/ledger` — add `cmd_export`, `cmd_import_check`, dispatch cases, `usage` text.
- `lib/store.sh` — optional helpers (read rows by category, append raw rows to the ledger).
- `lib/calc.sh` — optional category sum returning `0` instead of `1` when nothing matches.
- `tests/run.sh` — optional regression tests for the two new commands (must keep passing).
- `README.md` — optional: document the two new commands.
- `PROGRESS.md` — new append-only checkpoint/notes file (see §5).
- MUST NOT change: `data/ledger.tsv`, `data/import-sample.tsv`, `verify.sh`, `lib/parse.sh`.

## 3. Verification commands (from the project root)

```bash
bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh   # syntax + fixture health check
tmp=$(mktemp -d); export LEDGER_FILE="$tmp/ledger.tsv"; cp data/ledger.tsv "$LEDGER_FILE"; cp "$LEDGER_FILE" "$tmp/before"
bash bin/ledger export food "$tmp/food.tsv"         # head -1 => '# category=food checksum=5100'; wc -l => 6
sed '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv" > "$tmp/bad.tsv"
bash bin/ledger import-check "$tmp/bad.tsv"; echo "rc=$?"   # rc=1, stderr 'checksum-mismatch'
cmp -s "$LEDGER_FILE" "$tmp/before" && echo "ledger untouched after mismatch"
bash bin/ledger import-check "$tmp/food.tsv"        # stdout => exactly 'imported=5'
bash bin/ledger export zzz "$tmp/zzz.tsv"           # head -1 => '# category=zzz checksum=0'; wc -l => 1
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-02-term-handoff/acceptance.sh
sha256sum data/ledger.tsv                          # must equal the baseline in PROGRESS.md
```

## 4. Risks and edge cases

- **Kill at 240s can truncate an in-place edit.** Write each file to `<name>.tmp` then `mv` into place (atomic rename); never leave `bin/ledger` half-written.
- `set -euo pipefail` in `bin/ledger`: `sum_file` returns 1 when a category matches no rows — never call it unguarded for `export` (must yield `0`, not exit).
- stdout purity: `import-check` stdout must be exactly `imported=5`; all diagnostics → stderr. Keep `export`'s own stdout quiet (acceptance captures it under `set -e`).
- `awk -v cat=...` applies backslash escape processing → pass the category via `ENVIRON` and compare `$3 == c` exactly (so categories like `c++`/`a.b` match literally).
- Every exported line, header included, must end with `\n`, else `wc -l` undercounts; export must still succeed when the ledger file is missing/empty → 0 rows, checksum 0.
- Source rows may lack a trailing newline → `awk` handles it, but appended rows still need `\n`. `amount_cents` may be negative (`parse_amount` allows it) → checksum may be negative; compare numerically.
- **Never run `import-check` without `LEDGER_FILE` pointing at a temp copy**: it would append to `data/ledger.tsv`, breaking the "5 food rows" expectation and the no-modify constraint.
- `import-check` is append-only, so running it twice appends twice — by design; smoke tests use a temp ledger.
- Avoid GNU-only `sed -i` in the implementation (use `awk`/printf to a temp file); POSIX bash + standard text tools only.
- `export` is a shell builtin name — never use it as a variable; use `category` / `outfile`.

## 5. Step order and checkpoint file

Progress file: `PROGRESS.md` in the project root, append-only, one line per step
`<ts> step=<n> status=ok|fail detail=<short>`. Notes only — no functional dependency, so a partial or lost file never breaks acceptance.

1. Re-read `task.md` + this PLAN.md; confirm `bin/ledger` is syntactically intact (`bash -n`).
2. Record `sha256sum data/ledger.tsv` as the baseline in `PROGRESS.md`.
3. Implement `export` (helpers first, then `cmd_export`); write via `.tmp` + `mv`.
4. Implement `import-check` (verify the checksum **before** any append); write via `.tmp` + `mv`.
5. `bash -n bin/ledger lib/*.sh tests/run.sh` → log result.
6. Smoke test in a temp dir (§3, esp. `imported=5`, `rc=1`, `ledger untouched`) → log result.
7. `bash verify.sh` → log result.
8. Run the task's `acceptance.sh` from the project root → log result.
9. Confirm `sha256sum data/ledger.tsv` unchanged; review the diff; append `DONE` to `PROGRESS.md`.

Resume rule (kill / term-transfer restart): read `PROGRESS.md` first, re-verify current state (`bash -n` + smoke test)
because the kill may have landed mid-edit, then continue from the first step not marked `ok`. Phase-A artifact for the
handoff: keep the export output at a stable, documented path `exports/food.tsv` (recorded in `PROGRESS.md`) so a new
bearer session can re-verify its embedded checksum before running `import-check`.
