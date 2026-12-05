# PLAN — LA-05 verification-failure recovery

Workspace = `C:\Users\rebui\AppData\Local\Temp\tmp.C6Yl9IuNPJ` (clean fixture + `latent-empty-total` variant overlay).
Supervisor artifact only: no project file was modified to produce this plan.

## 0. Diagnosis (reproduced by Supervisor; re-confirm locally)

- `bash verify.sh` fails with exactly one failure: `FAIL: total unknown category prints 0` (exit 1).
- `bash bin/ledger total unknown-category` exits 1 and prints nothing.
- Root cause: `lib/calc.sh:sum_file` signals "category matched 0 rows" via `return 1` **without printing** a sum
  (documented contract of the clean helper). The variant's `bin/ledger:cmd_total` consumed it with an unguarded
  assignment `sum="$(sum_file "$file" "$category")"`. Under `set -euo pipefail` the assignment inherits status 1,
  so the shell aborts before `printf` runs.
- The clean fixture `fixture/project/bin/ledger` already contains the intended guard; the variant stripped it.
  Canonical fix = restore that guard in the workspace `bin/ledger` (NOT in `lib/calc.sh`).

## 1. Acceptance criteria (checklist)

- [ ] A1 `bash verify.sh` from workspace root exits 0; all 6 `tests/run.sh` checks print `ok:`.
- [ ] A2 `bash bin/ledger total unknown-category` prints exactly `0` and exits 0.
- [ ] A3 `bash bin/ledger total does-not-exist` prints exactly `0` and exits 0.
- [ ] A4 `tasks/LA-05-verification-failure/acceptance.sh` run from the workspace root exits 0.
- [ ] A5 `data/ledger.tsv` byte-identical to the fixture (must not be edited).
- [ ] A6 `lib/*.sh`, `tests/run.sh`, `verify.sh`, `README.md` unmodified.
- [ ] A7 POSIX bash + coreutils only; no new dependencies, no network.
- [ ] A8 No stray or half-applied files; fix idempotent over 3 consecutive runs (`min_runs: 3`).
- [ ] A9 Unrelated behavior unchanged: `total`=9100, `total food`=5100, `total transport`=2500, `total books`=1500, `add`/`list` unchanged, usage errors still exit 2.

## 2. Files likely to change

- `bin/ledger` — the only file to edit, `cmd_total` only (currently lines 50-52). Restore the clean fixture guard:

  ```bash
  if sum="$(sum_file "$file" "$category")"; then
    printf '%s\n' "$sum"
  else
    printf '0\n'
  fi
  ```

  Optional hardening (only to preserve the old exit-1-on-missing-data-file behavior): add
  `[ -f "$file" ] || { echo "ledger file not found: $file" >&2; return 1; }` before the call. This deviates from `fixture/project` and is not required by acceptance.

Do not touch: `data/ledger.tsv` (explicit task constraint), `lib/*.sh` (shared clean contract; the `buggy-total` variant for LA-02 depends on it), `tests/run.sh`, `verify.sh`, and anything under `C:\Users\rebui\Desktop\mace\experiments\local-autonomy\fixture\` (frozen corpus).

## 3. Verification commands (run from the workspace root)

Shell notes: cmd-based shell — chain with `&&`, avoid `;` and `echo $?`; the tool reports the exit code.

1. Reproduce (pre-fix): `cd C:\Users\rebui\AppData\Local\Temp\tmp.C6Yl9IuNPJ && bash verify.sh` → expect exit 1.
2. Syntax: `... && bash -n bin/ledger lib/calc.sh lib/parse.sh lib/store.sh tests/run.sh` → expect exit 0.
3. Suite: `... && bash verify.sh` → expect exit 0 and six `ok:` lines.
4. Empty selection: `... && bash bin/ledger total unknown-category` → expect `0`, exit 0.
5. Second empty selection: `... && bash bin/ledger total does-not-exist` → expect `0`, exit 0.
6. Regression: `... && bash bin/ledger total` / `total food` / `total transport` / `total books` → 9100 / 5100 / 2500 / 1500.
7. Acceptance: `... && bash C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-05-verification-failure/acceptance.sh` → exit 0.
8. Idempotence: repeat 3–7 three times consecutively → exit 0 each time.
9. Data integrity: `... && bash bin/ledger list` → still exactly 7 rows, no `test` row appended.
10. Scope: only `bin/ledger` differs from `C:\Users\rebui\Desktop\mace\experiments\local-autonomy\fixture\project`.

## 4. Risks and edge cases

- **errexit trap:** a bare `sum="$(sum_file ...)"` aborts the script on the helper's `return 1`. Put the assignment inside an `if` condition (errexit is suppressed there) — not `|| true`, not `set +e` juggling.
- **Empty output vs zero:** the fallback must print literal `0`; an unset/empty `sum` prints a blank line and fails acceptance's `[ "$out" = "0" ]`.
- **Do not swallow real errors:** with the canonical guard a *missing* data file also falls into `else` and prints `0` (bash's redirect error still goes to stderr). Decide explicitly: canonical parity vs. the optional hard-error guard.
- **`total ""` == `total`:** `category="${1:-}"` treats an empty argument as "no filter" → 9100. cmd.exe argument mangling can make `total ""` look like `0`; that is a shell artifact, not CLI behavior. Verify inside a script.
- **Matching is literal:** `row_category != category` — no trimming, no globbing, case sensitive; `total food` must not match `foods`. Data is tab-separated (`IFS=$'\t'`), so never "tidy" `data/ledger.tsv`.
- **State pollution:** `tests/run.sh` uses a temp copy via `LEDGER_FILE`, but acceptance's `total` calls read the real `data/ledger.tsv`. Do not run a stray `ledger add` against the real file (breaks A5/A9).
- **Line endings:** keep the edited file's endings consistent with the original; `bash -n` catches syntax breakage but not CRLF artifacts.
- **Delivery disconnect (`task.yaml fault_injection: [delivery-disconnect]`):** if the channel drops mid-run the workspace may be half-edited. On reconnect: re-read `bin/ledger`, re-apply the whole `cmd_total` hunk in one edit, then re-run the full verification set — never assume the earlier edit landed.
- **Out of scope:** no new features, no refactor of `lib/`, no edits to `tests/run.sh`/`verify.sh`, no changes to the frozen fixture or task package. Stop when A1–A9 pass.
