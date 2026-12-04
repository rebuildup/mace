# PLAN.md - LB-02 export + verified import pipeline (Supervisor plan for the Worker)

Scope: THIS directory is the copied project root. Task `tasks/LB-02-term-handoff/task.md`; acceptance
`tasks/LB-02-term-handoff/acceptance.sh` run FROM THIS ROOT. POSIX bash only.

## 1. Acceptance criteria (checklist)

- [ ] `ledger export <category> <outfile>` writes every row whose category matches EXACTLY, as TSV, preceded by
      exactly ONE header line `# category=<category> checksum=<N>`; `<N>` = sum of `amount_cents` over the exported
      rows (0 if none match); rows keep their original four tab-separated fields (date, amount_cents, category, note).
- [ ] `export` creates missing parent dirs of `<outfile>`; unknown category -> exactly one line
      `# category=zzz checksum=0`, and `wc -l < file` == 1.
- [ ] `ledger import-check <file>` recomputes the checksum from the file's rows and compares it with the header;
      on mismatch print `checksum-mismatch` to stderr, exit 1, ledger NOT touched.
- [ ] On success append the rows to the ACTIVE ledger (honour `LEDGER_FILE` via `store_path`) and print exactly
      `imported=<n>` on stdout (for `food`: `imported=5`).
- [ ] `bash verify.sh` exits 0 (it runs `bash -n bin/ledger lib/*.sh tests/run.sh`, then `bash tests/run.sh`),
      and the frozen `acceptance.sh` exits 0 from this root.
- [ ] `data/ledger.tsv` byte-identical (sha256 `8671b400c8bec17a1d4c5b99e75574aee22405120c1777fef46250946912810e`);
      `data/import-sample.tsv` unchanged; existing `add` / `list` / `total` keep their behaviour and output.

Fixture constants (do not recompute): 7 rows, all CRLF; `food` = 5 rows (1200 lunch, 800 coffee, 1200 dinner,
1200 lunch DUPLICATE, 700 early lunch) -> checksum 5100; `transport` 2500; `books` 1500.

## 2. Files likely to change

- `lib/exchange.sh` (NEW) - row split/select, checksum sum, export writer, import verifier; `bin/ledger` - add
  `export` + `import-check` commands and usage, and `source` the new lib file.
- `lib/parse.sh` - optional shared `amount_is_valid` helper (today only `parse_amount`).
- `tests/run.sh` - optional pipeline checks (temp ledger copy ONLY); `README.md` - document commands (optional).
- `NOTES.md` (NEW) - durable work log (section 6).
- MUST NOT change: `data/ledger.tsv`, `data/import-sample.tsv`, `verify.sh`.

## 3. Verification commands (from the project root)

```bash
bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh
t=$(mktemp -d); cp data/ledger.tsv "$t/l.tsv"; export LEDGER_FILE="$t/l.tsv"
bash bin/ledger export food "$t/food.tsv"; head -1 "$t/food.tsv"; wc -l < "$t/food.tsv"   # checksum=5100, 6 lines
bash bin/ledger import-check "$t/food.tsv"                                                  # -> imported=5
cp "$t/food.tsv" "$t/bad.tsv"; sed -i '1s/checksum=.*/checksum=999999/' "$t/bad.tsv"
sha256sum "$t/l.tsv" > "$t/before"; bash bin/ledger import-check "$t/bad.tsv"; echo "rc=$?"   # rc=1
sha256sum -c "$t/before"                                            # ledger untouched
bash bin/ledger export zzz "$t/zzz.tsv"; head -1 "$t/zzz.tsv"; wc -l < "$t/zzz.tsv"  # checksum=0, 1 line
unset LEDGER_FILE; bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LB-02-term-handoff/acceptance.sh
sha256sum data/ledger.tsv        # must equal the hash in section 1
```

## 4. Risks and edge cases

- stdout of import-check must be EXACTLY `imported=<n>` (acceptance compares the whole captured string); keep export stdout minimal; every diagnostic to stderr.
- `set -euo pipefail`: `sum_file` returns 1 when a category matches no row, so `sum="$(sum_file ...)"` ABORTS the script - guard it (`if ...; then ...; else 0`) or use `|| true`.
- CRLF everywhere (incl. `data/ledger.tsv`): write the header with `printf '# category=%s checksum=%s\n'` (LF only); a heredoc embeds the script's CRLF and breaks `grep -q '^# category=zzz checksum=0$'`. Strip one trailing CR per row on read (`${line%$'\r'}`).
- Zero-row export must be exactly ONE line (no trailing blank) or `wc -l` becomes 2.
- NEVER run import-check against the default ledger while developing: it appends 5 more food rows, the acceptance then exports 10 and expects `imported=5` -> fail. Use a scratch `LEDGER_FILE` copy only.
- Verify BEFORE appending (acceptance checks the ledger is untouched on mismatch); `while IFS= read -r line` drops a last line without newline -> use `|| [ -n "$line" ]`.
- Category match is exact (no prefix/glob/case folding); a category may contain spaces.
- Amount must be integer `^-?[0-9]+$`; a non-numeric amount is a mismatch, not 0. Malformed rows or rows of another category -> reject with `checksum-mismatch` (exit 1). Blank lines: ignore, never count in `imported=`.
- Do NOT dedupe: the duplicate food row is data - all 5 must be exported and imported. Refuse to export onto the active ledger path. New `lib/*.sh` files are syntax-checked by verify.sh.

## 5. Step order

1. Read task.md + acceptance.sh; put the fixture constants in `NOTES.md`.
2. Implement `lib/exchange.sh` (select -> sum -> header+rows; verify -> append) and wire `export` / `import-check` into `bin/ledger` (+ usage, source the new lib file).
3. Add checks to `tests/run.sh` (temp ledger only) until `bash verify.sh` is green.
4. Scratch verification from section 3 incl. tamper test and ledger-untouched check; then run the frozen `acceptance.sh` from this root 2-3 times (exit 0 every time).
5. Final gate: ledger hash unchanged, no scratch files left in the root, results recorded in `NOTES.md`.

## 6. Checkpoint / progress files to maintain

- `NOTES.md` (project root): durable log - constants, per-phase status (export / import-check / verified), open issues, final checklist. Update after EVERY step; a resumed worker (kill, term transfer, new bearer) reads it first and continues from there.
- Phase state must be explicit: import-check APPENDS, so a resumed worker must NOT re-run it against the same ledger - NOTES.md records whether phase 2 ran and against WHICH ledger file.
- Scratch exports (`out/*.tsv`, temp ledgers) are disposable; keep them out of the project root at the end.
- Never create or edit anything under `.mace/`. Mace variant (B3): also call `mace_status`, send ONE delivery to the coordinator via `mace_send` with the marker id, and record the returned `delivery_id` in the final message.
