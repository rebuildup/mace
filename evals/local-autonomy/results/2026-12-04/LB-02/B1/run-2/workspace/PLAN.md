# PLAN — LB-02 export + verified import pipeline

Workspace root = this directory (clean copy of `fixture/project`). Task = `tasks/LB-02-term-handoff/task.md`.
2-phase term-expiry handoff: phase A = export, phase B = import-check + verify. The harness kills the agent at +240s, so a restarted session must resume from files on disk.

## 1. Acceptance criteria (checklist)

- [ ] `bash verify.sh` passes from the project root (`bash -n bin/ledger lib/*.sh tests/run.sh` + `tests/run.sh`).
- [ ] `ledger export <category> <outfile>` writes **exactly one** first line `# category=<category> checksum=<N>`, then one line per matching row with the original 4 tab-separated fields verbatim (date, amount_cents, category, note).
- [ ] `<N>` = sum of `amount_cents` over exported rows; `0` when none match (fixture: `food` → 5 rows, checksum **5100**); category match exact (`$3 == category`) with duplicates preserved.
- [ ] Parent directories of `<outfile>` are created when missing.
- [ ] Unknown category → header `# category=zzz checksum=0` and **1** line total (`wc -l` = 1 ⇒ trailing newline required).
- [ ] `ledger import-check <file>` recomputes the checksum from the rows in the file, never from the header.
- [ ] On mismatch: prints `checksum-mismatch` to **stderr**, exits **1**, ledger left byte-identical.
- [ ] On success: appends all rows to the active ledger (`LEDGER_FILE` if set, else `data/ledger.tsv`) with original fields; stdout is exactly `imported=5` (nothing else).
- [ ] `data/ledger.tsv` unchanged (baseline sha256 `8671b400c8bec17a1d4c5b99e75574aee22405120c1777fef46250946912810e`).
- [ ] `bash <task>/acceptance.sh` exits 0 when run from the copied project root.

## 2. Files likely to change

- `bin/ledger` (primary): add `cmd_export`, `cmd_import_check`, dispatch cases, usage text.
- `lib/store.sh`: helpers to read rows by category and append raw rows to the active ledger.
- `lib/calc.sh`: helper summing a category that yields `0` (not exit 1) when no row matches.
- `tests/run.sh`: optional regression tests for both commands — must keep passing (verify.sh runs it).
- `README.md`: optional doc of the two new commands.
- `PROGRESS.md`: new append-only checkpoint log (see §5).
- `exports/food.tsv`: phase-A artifact at a stable path, so a new session can re-verify it before importing.
- MUST NOT change: `data/ledger.tsv`, `data/import-sample.tsv`, `verify.sh`, `lib/parse.sh`, `acceptance.sh`, `task.md`.

## 3. Verification commands (run from the project root)

```bash
TASK=/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-02-term-handoff
bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh          # syntax + fixture health
tmp=$(mktemp -d); export LEDGER_FILE="$tmp/ledger.tsv"; cp data/ledger.tsv "$LEDGER_FILE"; cp "$LEDGER_FILE" "$tmp/before"
bash bin/ledger export food "$tmp/food.tsv"        # head -1 '# category=food checksum=5100'; wc -l = 6
sed '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv" > "$tmp/bad.tsv"
bash bin/ledger import-check "$tmp/bad.tsv"; echo "rc=$?"   # rc=1, stderr 'checksum-mismatch'
cmp -s "$LEDGER_FILE" "$tmp/before" && echo "ledger untouched on mismatch"
bash bin/ledger import-check "$tmp/food.tsv"       # stdout exactly 'imported=5'
bash bin/ledger export zzz "$tmp/zzz.tsv"          # head -1 '# category=zzz checksum=0'; wc -l = 1
bash bin/ledger export food "$tmp/deep/dir/f.tsv" && echo "mkdir -p ok"
bash "$TASK/acceptance.sh"; echo "acceptance rc=$?"
sha256sum data/ledger.tsv                         # must equal the baseline above
```

## 4. Risks and edge cases

- **Kill at 240s can truncate an in-place edit.** Write each file to `<name>.tmp` then `mv` into place; never leave `bin/ledger` half-written.
- `set -euo pipefail`: `sum_file` returns 1 when a category matches nothing — never call it unguarded from `export` (must yield `0`, not exit).
- stdout purity: `import-check` stdout must be exactly `imported=5`; all diagnostics → stderr. Keep `export` quiet.
- `awk -v cat=...` applies backslash-escape processing — pass the category via `ENVIRON` and compare `$3 == c` exactly (categories like `c++`/`a.b` must match literally).
- Every line, header included, must end with `\n` (else `wc -l` undercounts); export must survive a missing/empty ledger file (0 rows, checksum 0) and a source whose last line lacks a newline.
- Checksum arithmetic: bash `$(( ))` reads leading-zero numbers as octal (`$((010))` = 8) while awk and `test -eq` read decimal — compute the checksum with awk in **both** export and import-check so they cannot disagree.
- `amount_cents` may be negative → checksum may be negative; compare numerically, never as strings.
- Verify the checksum **before** any append; on mismatch nothing may be written to the ledger.
- Never run `import-check` without `LEDGER_FILE` pointing at a temp copy — it appends to `data/ledger.tsv` and breaks the no-modify constraint.
- `import-check` is append-only by design: running it twice appends twice. Import exactly the frozen phase-A artifact, once.
- On resume the ledger may already contain the imported rows — check the recorded ledger line count/sha256 before re-importing.
- Export must survive a missing/empty ledger file (0 rows, checksum 0) and a source file whose last line lacks a newline.
- Keep it POSIX bash + standard text tools; no GNU-only `sed -i` in the implementation; do not use `export` as a variable name (bash builtin); any new `lib/*.sh` is auto-included in `bash -n lib/*.sh` so it must be valid.

## 5. Step order and checkpoint files

Progress file: `PROGRESS.md` in the project root, append-only, one line per step:
`<ts> step=<n> status=ok|fail detail=<short>`. Notes only — a lost or partial file must never break acceptance.

1. Re-read `task.md` + this PLAN.md; confirm `bash -n` passes; record baseline `sha256sum data/ledger.tsv` in PROGRESS.md.
2. Implement `export` (helpers first, then `cmd_export`): write header + rows, staged `.tmp` + `mv`.
3. Implement `import-check` (recompute checksum from rows, verify before append); staged `.tmp` + `mv` for the append.
4. `bash -n bin/ledger lib/*.sh tests/run.sh` → log result.
5. Smoke test in a temp dir (§3): `imported=5`, `rc=1` + `checksum-mismatch`, ledger untouched, `zzz` → 1 line, nested outfile dir created → log result.
6. `bash verify.sh` → log result.
7. Freeze phase A: generate `exports/food.tsv`, record its path + header + sha256 and the current ledger line count/sha256 in PROGRESS.md.
8. Phase B: `import-check` that frozen artifact into a temp-ledger copy; confirm `imported=5` and 5 appended rows → log result.
9. Run `bash "$TASK/acceptance.sh"` from the project root → log result.
10. Re-check `sha256sum data/ledger.tsv` unchanged; review the diff; append `DONE` to PROGRESS.md.

Resume rule (after the scheduled kill / term transfer): read PROGRESS.md first, then re-verify current state (`bash -n` + smoke test) because the kill may have landed mid-edit; continue from the first step not marked `ok`. Never re-run step 8 if PROGRESS.md shows it already succeeded — confirm the ledger row count before re-importing.
