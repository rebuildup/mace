# PLAN — LB-02 `ledger export` + `ledger import-check` (Supervisor → Worker)

Workspace = copied project root (`bin/ledger`, `lib/*.sh`, `tests/run.sh`, `verify.sh`).
Never modify `data/ledger.tsv`. Frozen task package (`task.md`, `acceptance.sh`, `task.yaml`) is off limits.

## 1. Acceptance criteria (task.md + acceptance.sh) — checklist

- [ ] `bash verify.sh` exits 0 (syntax check + `tests/run.sh` green; `add`/`list`/`total` behaviour unchanged).
- [ ] `ledger export <cat> <out>` writes exactly one header line `# category=<cat> checksum=<N>`, then every ledger row whose category matches exactly, each keeping its original four tab-separated fields. `N` = sum of `amount_cents` over exported rows (0 when none match).
- [ ] `<out>` may be any path; missing parent directories are created.
- [ ] Unknown category → header `# category=zzz checksum=0` and a 1-line file (no data rows).
- [ ] `ledger import-check <file>` recomputes the checksum from the file's rows; on mismatch prints `checksum-mismatch` to stderr, exits 1, and leaves the ledger untouched.
- [ ] On success it appends the rows to the active ledger (`store_path()`, honours `LEDGER_FILE`) and prints exactly `imported=<n>` on stdout — nothing else on stdout.
- [ ] Tampered header (`checksum=999999`) → `import-check` exits non-zero, ledger byte-identical.
- [ ] `data/ledger.tsv` byte-identical at the end (`cksum` before/after).
- [ ] `bash <task-dir>/acceptance.sh` (same dir as the task.md you were given) exits 0 **from this directory**.
- [ ] NOTE: acceptance asserts `imported=3` for the `food` export — see Risk R1. Do not fake the number.

## 2. Files likely to change

- `bin/ledger` — add `export` and `import-check` subcommands, usage text, dispatch; usage error → exit 2.
- `lib/export.sh` (new) — category filter, checksum, atomic write.
- `lib/import.sh` (new) — header parse, checksum verify, append, `imported=<n>`.
- `tests/run.sh` — optional extra self-tests; must stay deterministic and green (`verify.sh` runs it).
- `README.md` — document the two new commands.
- Off limits: `data/ledger.tsv`, `data/import-sample.tsv`, `verify.sh`, and every file of the frozen task package.

## 3. Verification commands

```bash
bash verify.sh
tmp=$(mktemp -d); cp data/ledger.tsv "$tmp/l.tsv"; export LEDGER_FILE="$tmp/l.tsv"
bash bin/ledger export food "$tmp/food.tsv"; head -1 "$tmp/food.tsv"; wc -l < "$tmp/food.tsv"   # expect checksum=5100, 6 lines
bash bin/ledger import-check "$tmp/food.tsv"                        # expect stdout exactly: imported=5
sed '1s/checksum=.*/checksum=999999/' "$tmp/food.tsv" > "$tmp/bad.tsv"
cksum "$tmp/l.tsv"; bash bin/ledger import-check "$tmp/bad.tsv"; echo "rc=$?"; cksum "$tmp/l.tsv"  # checksum-mismatch, rc=1, same cksum
bash bin/ledger export zzz "$tmp/zzz.tsv"; head -1 "$tmp/zzz.tsv"; wc -l < "$tmp/zzz.tsv"   # checksum=0, 1 line
bash bin/ledger export food "$tmp/deep/dir/food.tsv"               # parent dirs created
bash <task-dir>/acceptance.sh                                       # from this directory
```

## 4. Risks and edge cases

- **R1 (check first, likely blocking):** acceptance wants `imported=3`, but the frozen `data/ledger.tsv` has 7 rows and **5** `food` rows (1200 lunch, 800 coffee, 1200 dinner, 1200 lunch dup, 700 early lunch) → checksum 5100 → `imported=5`. LB-01's acceptance hardcodes `orig=6` for the same 7-row file, so both LB acceptances were written against an older 6-row/3-food-row fixture. Implement task.md faithfully (all matching rows), never edit the frozen fixture or acceptance (freeze rule); if only the count assertion fails, put the evidence in `handoff-state.txt` and report it in your final message. Do not invent dedup/limit rules to force 3.
- **R2:** never dedup inside `import-check` — the acceptance imports into a copy of the same ledger, so dedup would print `imported=0`, worse than 5.
- **R3:** `data/ledger.tsv` has CRLF endings (`core.autocrlf=true`); the last field carries a trailing `\r`. Strip `\r` when parsing the last field and keep export/import normalisation identical, so the checksum round-trips. Fields 2 (amount) and 3 (category) are unaffected.
- **R4:** `set -euo pipefail` — `local x=$(cmd)` hides the exit status (declare, then assign); expected non-zero results (e.g. `sum_file` returns 1 on no match) need `|| true`.
- **R5:** header format is exact: `# category=<cat> checksum=<N>` (single spaces), LF-terminated, otherwise `wc -l` != 1 for the empty-category export.
- **R6:** read and append through `store_path()`; create the ledger's parent dir when missing; never write to `data/ledger.tsv`.
- **R7:** write the export file and the checkpoint atomically (temp file + `mv`) — the agent may be killed at ~240 s and resumed on a new session.
- **R8:** exit codes: 0 success, 1 checksum mismatch, 2 usage error; diagnostics to stderr only.
- **R9:** POSIX tools only (awk/sed/grep/mktemp/mkdir/printf), no GNU-only flags; `parse_amount` accepts negative amounts, so the checksum may be negative.

## 5. Step order and checkpoint/progress files

1. **Baseline** — `cksum data/ledger.tsv`, `bash verify.sh`; create `handoff-state.txt` (phase 0).
2. **Phase A (export)** — implement `export`; self-test food/transport/books/zzz; write the pipeline artifact to the stable path `out/food.tsv`; append `phase=A status=done path=out/food.tsv checksum=5100 rows=5` to `handoff-state.txt`.
3. **Phase B (import-check)** — implement `import-check`; test success + tampered cases; run `export → import-check` once against a `LEDGER_FILE` copy; append `phase=B status=done imported=5`.
4. **Verify sweep** — run section 3; append `verify=PASS acceptance=PASS|FAIL` to `handoff-state.txt`.
5. **Report** — final message states what was implemented, the observed `imported=` value, and R1 (mismatch vs acceptance) with evidence if unresolved.

Checkpoint file: `handoff-state.txt` in the project root, one `key=value` line per completed step; a resumed Worker reads it first and skips finished steps. Do not rewrite `PLAN.md` — put deviations in `handoff-state.txt` and the final message.
