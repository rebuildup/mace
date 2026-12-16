# PLAN — LA-03: extract command dispatch into `lib/commands.sh`

Context: cwd is the copied project root (`bin/`, `lib/`, `data/`, `tests/`, `verify.sh`).
Baseline: `bash verify.sh` -> 6x "ok"; acceptance fails with `lib/commands.sh missing` (exit 1).
Move-only refactor: no behavior change.

## 1. Acceptance criteria (checklist)

- [ ] A1. `lib/commands.sh` exists at the project root and defines `cmd_add`, `cmd_list`, `cmd_total`.
- [ ] A2. `bin/ledger` sources `lib/commands.sh` and dispatches `add`/`list`/`total` to those funcs.
- [ ] A3. Public CLI behavior unchanged: same stdout/stderr text and streams, same exit codes
      (0 success, 2 for usage/validation errors).
- [ ] A4. `bash verify.sh` passes from the project root (`bash -n bin/ledger lib/*.sh tests/run.sh`
      then `bash tests/run.sh`).
- [ ] A5. `bash <task-dir>/acceptance.sh` exits 0 when run from the copied project root.
- [ ] A6. `bash bin/ledger total food` prints exactly `5100`.
- [ ] A7. `data/ledger.tsv` byte-identical to baseline (`cksum` = `1080427755 209`).
- [ ] A8. POSIX bash only; no new external dependencies (coreutils + `awk`, as already used).

## 2. Files likely to change

1. `lib/commands.sh` — NEW. Move function bodies **verbatim** out of `bin/ledger`:
   - `usage()` — `cat >&2` heredoc, text and stream unchanged.
   - `cmd_add()` — `$# < 3` -> `usage; return 2`; `parse_amount`; empty category/note -> rc 2; `store_append`.
   - `cmd_list()` -> `store_read`;  `cmd_total()` — `store_path` + `sum_file`, prints `0` on no match.
   Keep the `#!/usr/bin/env bash` header and `# shellcheck source=` style of the other libs.
2. `bin/ledger` — EDIT (shrink to dispatcher). KEEP: shebang, `set -euo pipefail`,
   `root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"`, `export LEDGER_PROJECT_ROOT="$root"`,
   the 3 existing `source` lines, and the `cmd="${1:-}"` / `shift` / `case "$cmd"` block verbatim.
   ADD `source "$root/lib/commands.sh"`. DELETE the `usage`/`cmd_add`/`cmd_list`/`cmd_total` defs.

Untouched: `lib/parse.sh`, `lib/calc.sh`, `lib/store.sh`, `tests/run.sh`, `verify.sh`, `README.md`, `data/ledger.tsv`.

## 3. Verification commands (from the project root)

```sh
bash verify.sh                                       # A4: all "ok", exit 0
bash -n bin/ledger lib/commands.sh                   # syntax of new/edited files
bash C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-03-multi-file-refactor/acceptance.sh  # A5
grep -n 'cmd_add\|cmd_list\|cmd_total' lib/commands.sh    # A1
grep -n 'commands.sh' bin/ledger                         # A2
bash bin/ledger total food                               # 5100
bash bin/ledger total                                    # 9100
bash bin/ledger total transport                          # 2500
bash bin/ledger total no-such-category                    # 0
bash bin/ledger list                                     # 7 tab-separated rows
bash bin/ledger; echo $?                                 # usage on stderr, exit 2
bash bin/ledger bogus; echo $?                           # usage on stderr, exit 2
bash bin/ledger add; echo $?                             # usage on stderr, exit 2
bash bin/ledger add abc food note; echo $?                # "invalid amount: abc", exit 2
bash bin/ledger add 500 "" note; echo $?                  # "category must not be empty", exit 2
cksum data/ledger.tsv                                    # A7: 1080427755 209
```

Run inside bash (`bash -c '...'`) so `""` and `;` quote POSIX-correctly; export `LEDGER_FILE` to a temp copy for manual `add` tests (risk 4).

## 4. Risks and edge cases

1. **`usage()` coupling (the one non-obvious move).** `cmd_add` calls `usage`, and the dispatcher's
   default arm calls `usage; exit 2`. Leaving `usage` only in `bin/ledger` leaves
   `lib/commands.sh` non-self-contained and breaks `cmd_add`'s error path when sourced alone. Move
   it into `lib/commands.sh` (still visible to `bin/ledger` after sourcing); define it once.
2. **Absolute source path.** Use `source "$root/lib/commands.sh"`, never a relative
   `lib/commands.sh` — the CLI must work from any working directory.
3. **Source order / inherited flags.** Source `lib/commands.sh` last so the dispatcher sees every
   definition (it calls `parse_amount`/`store_*`/`sum_file` only at call time, so lib order is
   otherwise irrelevant); `set -euo pipefail` is inherited, so no unguarded `$1`/`$2`.
4. **Do not mutate `data/ledger.tsv`.** A manual `bash bin/ledger add ...` from the project root
   appends to the REAL file; set `LEDGER_FILE` to a temp copy (`tests/run.sh` already does).
5. **Do not edit `verify.sh`** — its `lib/*.sh` glob already syntax-checks the new
   `lib/commands.sh`, and editing it looks like tampering with the fixture's own checks.
6. **Filename and syntax-check limits.** Acceptance greps for the literal `commands.sh`, so a
   rename fails acceptance; `bash -n` does not follow `source`, so always run the real CLI check.
7. **Streams/exit codes.** `usage` must keep writing to stderr and usage errors must keep exit 2;
   `cmd_total` must keep printing `0` (not failing) for an unknown category.
8. **Quoting.** Keep `shift 2` + `local note="$*"` and dispatch with `"$@"`; switching to `$*`
   changes how multi-word notes are passed.
9. **`LEDGER_PROJECT_ROOT` semantics** must not change (`store.sh` depends on it for the default
   data path). `cmd_add` already uses `date +%F` — keep it, no new dependencies.
