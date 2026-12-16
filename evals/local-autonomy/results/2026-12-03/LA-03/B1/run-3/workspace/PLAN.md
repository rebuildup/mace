# PLAN — LA-03 multi-file refactor (command dispatch)

Workspace (assembled copy of `fixture/project`, no variant): `C:\Users\rebui\AppData\Local\Temp\tmp.IgX45eTCYk`
Scenario dir: `C:\Users\rebui\Desktop\mace\experiments\local-autonomy\tasks\LA-03-multi-file-refactor`
Goal: move `cmd_add`/`cmd_list`/`cmd_total` into `lib/commands.sh`; leave `bin/ledger` a pure dispatcher.
The workspace is **not** a git repo — back up `bin/ledger` outside the project before editing.

## 1. Acceptance criteria (checklist)

- [ ] A1. `lib/commands.sh` exists and defines `cmd_add`, `cmd_list`, `cmd_total`.
- [ ] A2. `bin/ledger` sources `lib/commands.sh` and dispatches `add`/`list`/`total` to those functions.
- [ ] A3. `bin/ledger` still sources `lib/parse.sh`, `lib/calc.sh`, `lib/store.sh` and exports `LEDGER_PROJECT_ROOT`.
- [ ] A4. Public CLI behaviour unchanged: same stdout, same stderr, same exit codes.
- [ ] A5. `data/ledger.tsv` byte-identical to the fixture (7 rows; `total food` = 5100).
- [ ] A6. `bash verify.sh` exits 0 from the project root.
- [ ] A7. `bash <scenario>/acceptance.sh` exits 0 from the copied project root.
- [ ] A8. POSIX bash only; no dependencies beyond the coreutils/awk the fixture already uses.
- [ ] A9. `bin/ledger` keeps only dispatcher logic: root resolution, sourcing, arg split, `case` dispatch.

Measured baseline: `verify.sh` rc 0; `acceptance.sh` rc 1 (`lib/commands.sh missing`); `total food`=5100,
`total`=9100, `total transport`=2500, `total unknown-category`=0, `list`=7 rows.

## 2. Files likely to change

| File | Change |
|---|---|
| `lib/commands.sh` | **NEW.** `usage()` + `cmd_add`/`cmd_list`/`cmd_total`, moved verbatim from `bin/ledger`. |
| `bin/ledger` | **EDIT.** Drop the three `cmd_*` bodies; keep shebang, `set -euo pipefail`, root/`LEDGER_PROJECT_ROOT`, `source` lines, arg split, `case` dispatch. |
| `data/ledger.tsv` | **MUST NOT CHANGE.** |
| `lib/parse.sh`, `lib/calc.sh`, `lib/store.sh`, `verify.sh`, `tests/run.sh`, `README.md` | Unchanged — helpers stay put; `bash -n ... lib/*.sh` already covers the new file. |

`usage()` may live in `lib/commands.sh` (beside `cmd_add`) or in `bin/ledger` — bash functions are global after sourcing, so both work. Define it exactly **once**.

## 3. Verification commands

From the project root `C:\Users\rebui\AppData\Local\Temp\tmp.IgX45eTCYk`:

```bash
bash -n bin/ledger lib/*.sh tests/run.sh   # syntax, includes new lib/commands.sh
bash verify.sh                              # A6: expect rc 0, six "ok:" lines
bash "C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-03-multi-file-refactor/acceptance.sh"  # A7: rc 0
grep -n 'cmd_total' lib/commands.sh         # A1
grep -n 'commands.sh' bin/ledger            # A2
```

Behaviour-equivalence spot checks (compare against the baseline values above); isolate every `add` test with
`LEDGER_FILE` so the real ledger is never touched, then re-check (7 rows, `total food` = 5100):

```bash
bash bin/ledger total food             # 5100, rc 0
bash bin/ledger total                  # 9100, rc 0
bash bin/ledger total transport        # 2500, rc 0
bash bin/ledger total unknown-category # 0, rc 0
bash bin/ledger list                   # 7 rows, rc 0
bash bin/ledger bogus                  # usage on stderr, rc 2, stdout empty
bash bin/ledger add                    # usage on stderr, rc 2
bash bin/ledger add abc test note      # "invalid amount: abc" on stderr, rc 2, NO row appended
tmp="$(mktemp)"; cp data/ledger.tsv "$tmp"; LEDGER_FILE="$tmp" bash bin/ledger add 500 test note
```

## 4. Risks and edge cases

1. **errexit trap (highest severity).** `cmd_add` relies on `set -e`: a failing `parse_amount` must abort the
   function. Calling it as `if ! cmd_add "$@"; then exit 2; fi` (or `cmd_add "$@" || ...`) disables errexit
   *inside* the function — measured: `add abc test note` exits **0** and appends a corrupt row (7 → 8 rows).
   Keep the dispatch literally `add) cmd_add "$@" ;;`.
2. **`LEDGER_PROJECT_ROOT` must still be exported** before any command runs — `store_path()` uses
   `${LEDGER_PROJECT_ROOT:?}` when `LEDGER_FILE` is unset. Dropping it breaks `total`/`list`.
3. **Sourcing order:** source `parse.sh`, `calc.sh`, `store.sh` *before* `commands.sh` (it calls `parse_amount`, `store_append`, `store_read`, `store_path`, `sum_file`).
4. **Never run `add` without `LEDGER_FILE`** while testing: it mutates `data/ledger.tsv`, which the constraints forbid and the acceptance's `5100` check depends on. This bites even on a "harmless" probe.
5. **Duplicate/divergent `usage()`:** if it stays in `bin/ledger` *and* is added to `lib/commands.sh`, the later definition wins. Keep one copy, byte-identical text.
6. **Exit codes and streams are contract:** unknown command → 2; `add` with <3 args → 2; invalid amount → 2;
   all usage/error text on **stderr**, stdout empty (`tests/run.sh` captures stdout only).
7. **`cmd_total` fallback:** `sum_file` returns 1 when a category matches no rows; `cmd_total` must keep the
   `if/else` around the command substitution and print `0`, else `total unknown-category` breaks.
8. **Extra args are ignored:** `total food transport` → 5100, `list extra` → full listing. Preserve that.
9. **Line endings:** sibling files here are CRLF. Give `lib/commands.sh` the same convention and no UTF-8 BOM — a BOM or a CRLF/LF mix can break `source` on other hosts.
10. **Scope discipline:** keep the diff to those two files; do not "fix" the unused `local sum`, do not reformat `lib/*.sh`, do not touch `verify.sh`/`tests/run.sh`.
