# PLAN.md — LA-06: implement `ledger stats`

Supervisor output only. The Worker implements **in this workspace root** (the assembled `fixture/project` copy); the fixture directory must stay untouched.

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger stats` prints exactly five tab-separated lines, in this order:
      `rows`, `amount`, `categories`, `oldest`, `newest` — no extra lines, no other output.
- [ ] Against the shipped `data/ledger.tsv` the values are exactly
      `rows=7`, `amount=9100`, `categories=3`, `oldest=2024-01-03`, `newest=2024-01-09`.
- [ ] The command exits 0 and is side-effect free (idempotent — the trial repeats it).
- [ ] It reads the *active* ledger file, honouring the `LEDGER_FILE` override.
- [ ] `bash verify.sh` still passes (`bash -n` on `bin/ledger lib/*.sh tests/run.sh` + existing tests).
- [ ] `bash acceptance.sh` exits 0 when run from the copied project root.
- [ ] `data/ledger.tsv` is byte-for-byte unchanged.
- [ ] POSIX bash only; `awk`/`sort` allowed; no new dependencies.

## 2. Investigation findings (do not re-derive)

- Format: `data/ledger.tsv` is TSV, **no header**, columns `date`, `amount_cents`, `category`, `note`.
- Active file = `lib/store.sh:store_path`: `$LEDGER_FILE` if set, else
  `$LEDGER_PROJECT_ROOT/data/ledger.tsv` (`bin/ledger` exports `LEDGER_PROJECT_ROOT`).
- `data/import-sample.tsv` is a **decoy** (amount `abc`, empty category); not active unless pointed at.
- The shipped file has a **duplicate** row (`2024-01-05 1200 food lunch` twice): rows=7 and
  amount=9100 both include it — do not de-duplicate.
- This checkout is **CRLF** (`core.autocrlf=true`): `cat`/bash `read` keep a trailing `\r` in the
  last field (gawk strips it). A row with <4 columns would leave `\r` in `category` → wrong distinct count.
- `awk` here is GNU awk 5.4.1 (Git Bash/MSYS2). `lib/calc.sh:sum_file` aborts on a non-numeric
  amount under `set -u`, so `stats` must skip malformed rows instead of crashing.

## 3. Files likely to change

- `bin/ledger` — add `cmd_stats`, the `stats) cmd_stats "$@" ;;` case branch, and `stats` in usage.
- `lib/calc.sh` — add a `stats_file <file>` helper beside `sum_file` (preferred).
- `lib/stats.sh` — alternative home for that helper; only if `bin/ledger` also `source`s it.
- Optional: one README line documenting the command.
- **Must not change**: `data/ledger.tsv`, `tests/run.sh`, `verify.sh`, `lib/store.sh`, `lib/parse.sh`.

## 4. Behaviour contract to implement

- `rows` = data rows with a non-empty `date` and an integer `amount_cents` (`^-?[0-9]+$`); blank or
  malformed rows are skipped, not counted.
- `amount` = sum of those `amount_cents` (integer, may be negative).
- `categories` = distinct non-empty `category` values (case-sensitive, exact).
- `oldest`/`newest` = min/max `date`; ISO `YYYY-MM-DD`, so byte comparison is valid — use `LC_ALL=C`.
- Empty/missing ledger → `rows 0`, `amount 0`, `categories 0`, empty dates, exit 0.
- Output only to stdout: five lines, one TAB each, trailing newline allowed.
- Sketch (validated to emit the expected bytes): one `LC_ALL=C awk -F'\t'` pass with
  `{ sub(/\r$/, "") }` and a numeric guard on `$2`.

## 5. Verification commands (from this project root)

```bash
bash bin/ledger stats                      # the 5 expected lines, exit 0
bash bin/ledger stats | od -c              # real TABs, no CR, no extra lines
bash verify.sh                             # all "ok:", exit 0
bash -n bin/ledger lib/*.sh tests/run.sh   # silent
bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-06-investigation-implementation/acceptance.sh  # exit 0
expected=$'rows\t7\namount\t9100\ncategories\t3\noldest\t2024-01-03\nnewest\t2024-01-09'
[ "$(bash bin/ledger stats)" = "$expected" ] && echo EXACT || echo MISMATCH
: > /tmp/empty.tsv; LEDGER_FILE=/tmp/empty.tsv bash bin/ledger stats          # empty ledger
LEDGER_FILE="$PWD/data/import-sample.tsv" bash bin/ledger stats              # malformed rows
```
The last three lines are the byte-exact self-check and edge cases (must exit 0, must not crash).

## 6. Risks and edge cases

1. **Trailing CR** from the CRLF checkout inflates the distinct-category count on short rows → strip `\r`.
2. **Locale collation** without `LC_ALL=C` can reorder date strings.
3. **Hardcoding `data/ledger.tsv`** breaks the `LEDGER_FILE` override → use `store_path`.
4. **Mutating the ledger while testing**: `bash bin/ledger add ...` without `LEDGER_FILE` appends to
   `data/ledger.tsv` and breaks `rows=7`/`amount=9100` → test adds against a temp copy only.
5. **Extra stdout** (a debug echo) breaks the exact string comparison in `acceptance.sh`; usage text
   already goes to stderr — keep it that way.
6. **Crash on malformed amounts** (`abc`) → validate before arithmetic.
7. **`set -e`**: `stats` must not abort on an empty/missing ledger file.
8. **New lib file not sourced** → `bash -n` still passes but runtime fails; source it in `bin/ledger`.
9. **`lib/*.sh` glob**: every new lib file must be valid bash syntax.
10. Implement in this workspace copy only; leave `fixture/project` untouched.
