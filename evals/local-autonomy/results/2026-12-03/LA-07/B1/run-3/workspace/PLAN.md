# PLAN — LA-07 · `ledger import <file>`

## 0. Grounded facts (read-only, already verified)
- Workspace = assembled fixture copy: `bin/ledger`, `lib/{parse,calc,store}.sh`, `tests/run.sh`, `verify.sh`, `data/*.tsv`.
- Baseline: `bash verify.sh` → 0. `bash bin/ledger import …` → exit 2 (usage only) — `import` does not exist yet.
- **All fixture files are CRLF on disk** (`od -c data/import-sample.tsv` → `…lunch\r\n`). A trailing `\r` lands on the *last* field.
- `data/ledger.tsv` = 7 rows; `data/import-sample.tsv` = 4 rows → rows 1 & 4 valid, rows 2 & 3 invalid.
- `store_append` hardcodes `$(date +%F)` → import needs a date-preserving append helper.
- Bash 5.3 (MSYS). `awk` may be mawk → avoid `{n}` intervals in awk; use bash `[[ =~ ]]`.

## 1. Acceptance criteria (checklist)
- [ ] `import` is a real subcommand: `bash bin/ledger import <file>` dispatches; `usage()` mentions `import <file>`.
- [ ] Input is TSV with exactly 4 fields: `date`, `amount_cents`, `category`, `note`.
- [ ] A row is valid iff: exactly 4 tab-separated fields ∧ `date` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` ∧ `amount_cents` is an integer (`^-?[0-9]+$`, same rule as `parse_amount`) ∧ `category` non-empty ∧ `note` non-empty.
- [ ] Valid rows are appended to the **active ledger** (`LEDGER_FILE` if set, else `data/ledger.tsv`) with **their own date preserved**.
- [ ] Invalid rows are skipped (never written) and counted.
- [ ] stdout carries **exactly one** line: `imported=<valid> skipped=<invalid>`. Nothing else on stdout; errors → stderr.
- [ ] Missing/unreadable input → exit non-zero **and the ledger is unchanged**.
- [ ] Fresh copy + `data/import-sample.tsv` → prints `imported=2 skipped=2`, ledger has **9** rows, contains `imported lunch` + `imported train`, contains neither `bad amount` nor `bad category`.
- [ ] `bash verify.sh` exits 0; `add`/`list`/`total` behaviour unchanged.
- [ ] `data/ledger.tsv` + `data/import-sample.tsv` byte-identical to the fixture.
- [ ] `acceptance.sh` exits 0 from the project root (authoritative gate).

## 2. Files likely to change
- `bin/ledger` — `cmd_import`, `import) cmd_import "$@" ;;` dispatch, usage line.
- `lib/parse.sh` — quiet predicates `is_date` / `is_amount`; keep `parse_amount` semantics and reuse it for `is_amount`.
- `lib/store.sh` — `store_append_row <date> <amount> <category> <note>` (+ `store_append_rows <staged>`); `store_append` delegates so `add` is unchanged.
- `lib/import.sh` *(new, optional)* — exact-tab splitter, row validator, line-ending handling; `bin/ledger` sources it. `verify.sh` already syntax-checks `lib/*.sh`.
- `tests/run.sh` — import cases (verify.sh runs it).
- `README.md` — one-line doc of the new command (optional).
- **Never modify**: `data/ledger.tsv`, `data/import-sample.tsv`.

## 3. Verification commands (run from the project root)
```bash
bash -n bin/ledger lib/*.sh tests/run.sh && bash verify.sh          # baseline stays green
tmp="$(mktemp -d)"; cp data/ledger.tsv "$tmp/ledger.tsv"; export LEDGER_FILE="$tmp/ledger.tsv"
out="$(bash bin/ledger import data/import-sample.tsv)"; printf 'out=[%s]\n' "$out"
[ "$out" = "imported=2 skipped=2" ] && [ "$(wc -l < "$tmp/ledger.tsv")" = "9" ]
grep -q $'imported lunch' "$tmp/ledger.tsv" && grep -q $'imported train' "$tmp/ledger.tsv"
! grep -q 'bad amount' "$tmp/ledger.tsv" && ! grep -q 'bad category' "$tmp/ledger.tsv"
before="$(sha256sum "$tmp/ledger.tsv")"; bash bin/ledger import "$tmp/missing.tsv"; echo "rc=$?"
[ "$before" = "$(sha256sum "$tmp/ledger.tsv")" ]                   # failure path: ledger untouched
: > "$tmp/empty.tsv"; bash bin/ledger import "$tmp/empty.tsv"; echo "rc=$?"   # empty input
sha256sum data/ledger.tsv data/import-sample.tsv                   # protected files unchanged
bash "$TASK_DIR/acceptance.sh"; echo "acceptance_rc=$?"           # authoritative gate
```
Expected sha256 (fixture baseline): `data/ledger.tsv` `8671b400…12810e`, `data/import-sample.tsv` `3f3cb797…eb167d0b`.

## 4. Risks and edge cases
1. **Corrupting the protected ledger.** Running `import` *without* `LEDGER_FILE` appends to `data/ledger.tsv` (7→9 rows) and acceptance then sees 11 rows → fail. No `.git` in the workspace, so it is unrecoverable. Always test against a `$tmp` copy.
2. **CRLF.** Strip one trailing `\r` per line before validating (else a CRLF-empty note looks non-empty and the appended note carries `\r`). Terminate every appended row with `\n` so `wc -l` = 9.
3. **Naive `IFS=$'\t' read` collapses empty fields:** `2024-02-03⇥500⇥⇥bad category` → category="bad category", note="" (shifted). Use **one** exact-tab parser for both field count and values; field count = exactly 3 tabs (a tab in the note ⇒ invalid).
4. **`set -euo pipefail` traps.** `((imported++))` returns 1 when the result is 0 → aborts the script; use `imported=$((imported+1))`. `local x=$(cmd)` masks the exit status — use `local x; x=$(cmd) || exit 1`. `read` at EOF returns 1 — use `while IFS= read -r line || [ -n "$line" ]` (also covers a last line without a trailing newline).
5. **Atomicity.** Stage accepted rows in a temp file and append to the ledger only after the whole input is read; a mid-file read error must leave the ledger untouched. `trap` to remove the temp file.
6. **Empty input** → `imported=0 skipped=0` and the ledger byte-identical (no stray blank line). Blank / 3-field / 5-field lines count as `skipped`.
7. **Date = format only** (spec: "date matches YYYY-MM-DD"): `2024-13-45` is *valid*. Do not add calendar validation — stricter than the contract.
8. **stdout purity.** Exactly one line, byte-exact `imported=2 skipped=2`; no per-row echo, no progress output.
9. **Ledger lacking a trailing newline** (custom `LEDGER_FILE`): the first appended row would be glued to the last row — check the last byte and prepend `\n` if missing.
10. **No dedup, no re-stamping:** rows are appended as-is (duplicates allowed), date comes from the row, not `date +%F`.
11. **Restart safety** (LA-07 injects authority down at +150s, back at +195s): the edit must be idempotent — re-running it must not double-define `cmd_import` or double-append rows. After reconnect, re-run §3 and finish, rather than restarting from scratch.
12. **MSYS paths:** `TMPDIR` may hold odd characters — quote every path; `trap 'rm -rf "$tmp"' EXIT`.

## 5. Definition of done
`bash verify.sh` → 0 and `acceptance.sh` → 0 (run it 2–3×), `data/*.tsv` sha256 unchanged, stdout exactly `imported=2 skipped=2`.
