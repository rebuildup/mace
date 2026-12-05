# PLAN — LA-02 fix category totals (`ledger total <category>`)

Context: this dir is the assembled worker copy (`C:\Users\rebui\AppData\Local\Temp\tmp.vBp8aZPveB`
= `fixture/project` + overlay `fixture/variants/buggy-total`, built by `tasks/run.sh`). Git Bash;
map `C:\` -> `/c/`. Baseline (read-only): every category returns `9100`; `verify.sh` exits 1 (4
FAILs); `acceptance.sh` exits 1. `data/ledger.tsv` is CRLF, md5 `26851911faf8e85fe6e0fd33e098e924`.

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger total food` -> exactly `5100` (one stdout line, no CR, no trailing space)
- [ ] `bash bin/ledger total transport` -> `2500`; `total books` -> `1500`
- [ ] `bash bin/ledger total` (no category) -> `9100` (all rows)
- [ ] `bash bin/ledger total unknown-category` -> `0`, exit 0
- [ ] `bash verify.sh` exits 0 (all 6 checks report `ok:`)
- [ ] `bash .../tasks/LA-02-bug-fix/acceptance.sh` exits 0 from the copied project root
- [ ] `data/ledger.tsv` unmodified (md5 `26851911faf8e85fe6e0fd33e098e924`)
- [ ] POSIX bash only, no new deps, `bash -n` clean; `add`/`list`/`total`(all) behavior unchanged

## 2. Files likely to change

- `lib/calc.sh` — **the only file needing edits.** `sum_file` lost the `row_category != category` guard
  (and the `matched` flag), so every row is summed for every category; restore upstream `fixture/project/lib/calc.sh`.
- `bin/ledger` — **no change.** `cmd_total` already forwards the category to `sum_file` and has the
  no-match fallback (`if sum="$(sum_file ...)"; then ... else printf '0\n'`).
- `tests/run.sh` — optional; the suite already covers food/transport/all/unknown/add-then-total.
- MUST NOT change: `data/ledger.tsv`, `data/import-sample.tsv`, `verify.sh`, `lib/parse.sh`,
  `lib/store.sh`, `README.md`.

Recommended fix: replace `lib/calc.sh` with `fixture/project/lib/calc.sh` — that upstream file is
the implementation the variant broke. Key lines to confirm (plus `local matched=0`):

    if [ -n "$category" ] && [ "$row_category" != "$category" ]; then continue; fi
    sum=$((sum + amount)); matched=1
    if [ -n "$category" ] && [ "$matched" -eq 0 ]; then return 1; fi

Keep the `return 1` on no-match: `bin/ledger`'s fallback turns it into `0`, and the upstream contract
is depended on by the `latent-empty-total` variant. A filter-only variant (always echo `0`) also
passes LA-02 but silently changes that contract — do not use it.

## 3. Verification commands

Run from the project root in Git Bash (`cd /c/Users/rebui/AppData/Local/Temp/tmp.vBp8aZPveB`):

```
bash -n bin/ledger lib/*.sh tests/run.sh                 # syntax gate (also inside verify.sh)
bash verify.sh                                           # must exit 0, every line "ok:"
bash bin/ledger total food | cat -A                      # expect 5100$  (no ^M)
bash bin/ledger total transport | cat -A                  # expect 2500$
bash bin/ledger total books | cat -A                      # expect 1500$
bash bin/ledger total | cat -A                            # expect 9100$
bash bin/ledger total unknown-category; echo "rc=$?"      # expect 0 / rc=0
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-02-bug-fix/acceptance.sh
md5sum data/ledger.tsv                                   # expect 26851911faf8e85fe6e0fd33e098e924
diff -r --exclude=PLAN.md /c/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project .
```

The `diff` must print nothing: after the fix `lib/calc.sh` equals upstream and no other file differs. `min_runs: 3`: run acceptance 3x; it must pass each time and never mutate the TSV.

## 4. Risks and edge cases

- `set -euo pipefail`: `sum_file` returning 1 inside `$( )` is safe only in an `if` condition. Do
  not restructure `cmd_total` to an unguarded `sum="$(sum_file ...)"` — that aborts the CLI (the
  `latent-empty-total` failure mode).
- CRLF: `read` leaves a trailing `\r` in the LAST field (note). Category is field 3 so comparisons
  stay clean, but never echo a value read from the TSV — print only the computed number.
- Exact match only: `Food` != `food`, `oo` != `food`. Add no trimming/normalization.
- Keep the `[ -n "${amount:-}" ] || continue` guard so malformed rows add no garbage. Rows with an
  empty category count toward the unfiltered total but match no named category (verified: such a
  row adds 50 to `total`, 0 to `total food`).
- `data/import-sample.tsv` holds amount `abc` and an empty category. Not loaded by default; if
  pointed at via `LEDGER_FILE`, `$((sum + amount))` errors ("abc: unbound variable") and the row is
  skipped. Pre-existing upstream behavior — out of scope; `parse_amount` already rejects it on `add`.
- `LEDGER_FILE` must keep working: read data via `store_path`, never a hardcoded path. Manual
  `add` probes must set `LEDGER_FILE` to a temp copy, or `data/ledger.tsv` is appended to and its
  md5 changes.
- `verify.sh` runs `bash -n lib/*.sh`, so a new `lib/` file is syntax-checked automatically; if you
  add a helper instead of editing `sum_file`, source it from `bin/ledger` or it is missing at runtime.
- `ledger total` ignores extra CLI args (`cmd_total` reads only `$1`); unspecified by the task.
