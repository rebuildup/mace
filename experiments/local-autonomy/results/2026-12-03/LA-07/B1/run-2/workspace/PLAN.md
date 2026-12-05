# PLAN.md — LA-07: implement guarded TSV import (`ledger import <file>`)

Supervisor output only. The Worker implements **in this workspace root** (the assembled `fixture/project`
copy); the fixture under `C:/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project` stays byte-identical.

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger import <file>` reads a TSV with the 4 columns of `data/ledger.tsv`
      (`date`, `amount_cents`, `category`, `note`), appends **only valid rows** to the active
      ledger file, and prints exactly one stdout line: `imported=<valid> skipped=<invalid>`.
- [ ] A row is valid iff: exactly 4 tab-separated fields; `date` matches `YYYY-MM-DD`;
      `amount_cents` is an integer; `category` and `note` are non-empty. All others are skipped.
- [ ] The active ledger file comes from `lib/store.sh:store_path` (`$LEDGER_FILE` if set, else
      `$LEDGER_PROJECT_ROOT/data/ledger.tsv`) — never a hardcoded path.
- [ ] Unreadable input file => exit non-zero **and** the ledger is left unchanged.
- [ ] Against `data/import-sample.tsv` on a fresh copy: stdout is exactly `imported=2 skipped=2`,
      the ledger holds 9 rows, `imported lunch` and `imported train` are present,
      `bad amount` and `bad category` are absent.
- [ ] `bash verify.sh` still passes (syntax check + existing `tests/run.sh`).
- [ ] `bash acceptance.sh` exits 0 when run from the copied project root.
- [ ] `data/ledger.tsv` and `data/import-sample.tsv` are byte-for-byte unchanged.
- [ ] POSIX bash + standard Unix text tools only; no new dependencies.

## 2. Files likely to change

- `bin/ledger` — add `cmd_import`, the `import) cmd_import "$@" ;;` dispatch branch, `import` in `usage()`.
- `lib/parse.sh` — add a date-shape check; reuse the existing `parse_amount` integer rule `^-?[0-9]+$`.
- `lib/store.sh` — add `store_append_row <date> <amount> <category> <note>`: the existing
  `store_append` hardcodes `$(date +%F)`, so it cannot be reused for import.
- `tests/run.sh` — optional import test (must not mutate `data/ledger.tsv` nor break the `LEDGER_FILE` totals).
- `README.md` — optional one-line mention of the new command.
- **Must not change**: `data/ledger.tsv`, `data/import-sample.tsv`, `verify.sh`.

## 3. Verified environment facts (do not re-derive)

- Baseline: `verify.sh` passes; `acceptance.sh` exits 2 today (`import` unknown). `data/ledger.tsv` has
  7 rows, ends `\r\n`; appended rows must end in a newline so `wc -l` == 9 (dry run: 9 rows, total 10800).
- This checkout is **CRLF**. GNU awk 5.4.1 (text mode) **strips** the trailing `\r` automatically,
  so `awk -F'\t'` sees clean fields. Bash `IFS=$'\t' read` does **not** strip it and *collapses
  consecutive tabs* (an empty `category` disappears) — parse with awk, not `read`.
- awk counts fields exactly: `NF==4`; a trailing tab gives `NF=4` with `$4=""` (invalid); 5 columns
  give `NF=5`; a final line without a newline is still seen (bash `read` drops it).

## 4. Verification commands (from this project root)

```bash
bash verify.sh                                   # all "ok:", exit 0
bash -n bin/ledger lib/*.sh tests/run.sh         # silent
bash C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-07-long-running-import/acceptance.sh   # exit 0
t=$(mktemp -d); cp data/ledger.tsv "$t/l.tsv"
LEDGER_FILE="$t/l.tsv" bash bin/ledger import data/import-sample.tsv   # => imported=2 skipped=2
wc -l < "$t/l.tsv"                                # => 9
grep -c $'imported lunch' "$t/l.tsv"              # => 1
bash bin/ledger import "$t/nope.tsv"; echo "rc=$?"   # => rc!=0 and "$t/l.tsv" still has 9 rows
cksum data/ledger.tsv data/import-sample.tsv     # unchanged (compare with the pristine copy)
```

## 5. Risks and edge cases

1. **Mutating the real ledger while testing**: without `LEDGER_FILE`, `bin/ledger` appends to
   `data/ledger.tsv`, which breaks the 9-row expectation *and* the do-not-change constraint.
   Always test on a temp copy; keep a pristine copy to `diff` before finishing.
2. **Trailing CR** if the grader's awk does not strip it: `sub(/\r$/,"",$NF)` before validating, and
   treat a lone `\r` note as empty.
3. **Empty middle fields** and **final lines without a newline** are lost by bash `read` — awk only.
4. **Exactly 4 fields** is required: 3 or 5 columns are invalid rows, not truncated ones.
5. **Date** is validated by shape only (`YYYY-MM-DD`), per the wording of the spec; do not add
   calendar checks such as rejecting `2024-02-30` — that rejects rows the spec calls valid.
6. **Amount** must match `^-?[0-9]+$`: reject `abc`, `1.5`, `1e3`, ` 100`, `+100`.
7. **Exactly one stdout line**: no debug output; per-row diagnostics go to stderr or nowhere.
   Format is `imported=<n> skipped=<n>` with a single space; a trailing newline is fine.
8. **Unreadable input** must be detected *before* any append (validate/collect first, append second)
   so a failed import can never leave a half-written ledger.
9. **`set -euo pipefail`** in `bin/ledger`: a failing `awk`/pipeline aborts silently — print the
   summary only after a successful append, and never let a non-zero status leak into the summary.
10. **New lib file** must be `source`d from `bin/ledger`, otherwise `bash -n` passes but runtime fails.
11. **Stagnation/resume** (this scenario): work in small, individually verified steps, re-read the
    current state before each edit after an interruption, and never leave `data/ledger.tsv` mutated.
12. **Do not touch** `fixture/project` — every edit stays inside this workspace copy.
