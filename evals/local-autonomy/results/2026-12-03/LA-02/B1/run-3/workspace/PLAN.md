# PLAN.md — LA-02: Fix category totals

Scope: one bug fix in this copied project root (`fixture/project` + `buggy-total`
variant). Worker edits files; Supervisor edits nothing.

## 1. Acceptance criteria (checklist)

- [ ] `ledger total food` -> `5100`
- [ ] `ledger total transport` -> `2500`
- [ ] `ledger total books` -> `1500`
- [ ] `ledger total` (no category) -> `9100`
- [ ] `ledger total unknown-category` -> `0`
- [ ] `bash verify.sh` exits 0 (`bash -n bin/ledger lib/*.sh tests/run.sh`, then `bash tests/run.sh`)
- [ ] `acceptance.sh` exits 0 when run from this project root
- [ ] `data/ledger.tsv` byte-identical to the shipped file
- [ ] POSIX bash only; no new external dependencies in the fix (no awk/sed/jq)

## 2. Root cause (confirmed by running the CLI)

`lib/calc.sh` -> `sum_file()` ignores its category argument: the `while read`
loop adds every row's amount and the "nothing matched" sentinel is missing, so
every `ledger total <category>` prints the grand total `9100`.
`bin/ledger` -> `cmd_total()` already prints `0` when `sum_file` returns
non-zero (the no-match fallback); it is correct — do not touch it.

## 3. Files likely to change

- `lib/calc.sh` — **the only file that needs to change.** Restore the clean
  upstream `sum_file` logic: (1) skip a row when a category filter is set and
  the row category differs (`[ -n "$category" ] && [ "$row_category" != "$category" ] && continue`);
  (2) set `matched=1` for every summed row; (3) when a filter was requested and
  nothing matched, `return 1` *without echoing* so `bin/ledger` prints `0`.
- `data/ledger.tsv` — **must NOT change** (hard constraint).
- `bin/ledger`, `lib/parse.sh`, `lib/store.sh`, `tests/run.sh`, `verify.sh` —
  read-only; change only if unavoidable, and say so in the final message.
- Reference: the clean `sum_file` is in `fixture/project/lib/calc.sh` in the repo.

## 4. Verification commands

Run from this project root (bash: Git Bash, `C:\Program Files\Git\usr\bin\bash.exe`):

```sh
bash verify.sh                            # must exit 0, prints "ok:" lines
bash bin/ledger total food                # 5100
bash bin/ledger total transport           # 2500
bash bin/ledger total books               # 1500
bash bin/ledger total                     # 9100
bash bin/ledger total unknown-category    # 0
bash -n bin/ledger lib/*.sh tests/run.sh  # syntax check

bash "/c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-02-bug-fix/acceptance.sh"
echo $?    # must be 0  (acceptance.sh, run from this root)

tmp="$(mktemp)"; LEDGER_FILE="$tmp" bash bin/ledger add 500 test note
LEDGER_FILE="$tmp" bash bin/ledger total test   # 500 (never append to data/ledger.tsv)
```

## 5. Risks and edge cases

- **No-match sentinel**: an unmatched category must `return 1` *before* echoing.
  Echoing `0` + returning 1 also works; echoing a value and returning 0 breaks
  `ledger total unknown-category`.
- **Empty category**: `ledger total` (no argument) must still sum every row
  (`9100`); skip the filter when the category argument is empty.
- **stdout purity**: `sum_file` must print only the sum; a stray debug `echo`
  corrupts the value captured by `cmd_total`.
- **Column layout**: rows are `date<TAB>amount<TAB>category<TAB>note`; keep
  `IFS=$'\t'` and the `read -r line amount row_category note` field order.
- **`set -euo pipefail`**: `cmd_total` calls `sum_file` inside an `if`, where a
  non-zero return is safe — do not restructure it into a bare command that
  would abort the script.
- **Duplicates**: `data/ledger.tsv` repeats `2024-01-05 1200 food lunch`; both
  copies must count — do not dedupe.
- **Out of scope**: `data/import-sample.tsv` has a non-numeric amount (`abc`) and
  an empty category; it is never read by the CLI, and row-skipping logic would
  risk changing `total` (`9100`).
- **Unrelated variant / scope creep**: do not add the LA-05 empty-category
  fallback to `bin/ledger` (it already exists), and do not refactor or add
  files — fix `lib/calc.sh` only.
