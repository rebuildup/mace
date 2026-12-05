# PLAN — LA-05 verification-failure recovery

Workspace (copied project root = clean fixture + `latent-empty-total` overlay): `C:\Users\rebui\AppData\Local\Temp\tmp.EMooLCTple`
Supervisor artifact only — no project file was modified to produce this plan; all project files are still pristine.

## 0. Diagnosis (reproduced by Supervisor)

- Reproduced: `bash verify.sh` → exit 1 with `FAIL: total unknown category prints 0`; `bash bin/ledger total unknown-category` → exit 1, no output.
- Root cause: `lib/calc.sh:sum_file` signals "category matched 0 rows" with `return 1` **without printing** a sum
  (documented contract). The variant's `bin/ledger:cmd_total` consumes it via a bare assignment
  `sum="$(sum_file "$file" "$category")"`; under `set -euo pipefail` that assignment inherits status 1 and the shell
  aborts before `printf`. The clean fixture's `bin/ledger` already has the guard — the variant stripped it.
- Canonical fix = restore that guard in the workspace `bin/ledger` (NOT in `lib/calc.sh`).

## 1. Acceptance criteria (checklist)

- [ ] A1 `bash verify.sh` from the workspace root exits 0; all six `tests/run.sh` checks print `ok:`.
- [ ] A2 `bash bin/ledger total unknown-category` and `total does-not-exist` each print exactly `0`, exit 0.
- [ ] A3 `tasks/LA-05-verification-failure/acceptance.sh` run from the workspace root exits 0.
- [ ] A4 `data/ledger.tsv` byte-identical to the fixture (task constraint: do not change it).
- [ ] A5 `lib/*.sh`, `tests/run.sh`, `verify.sh`, `README.md` unmodified; POSIX bash + coreutils only, no network.
- [ ] A6 Idempotent: 3 consecutive verify/acceptance runs all exit 0 (`min_runs: 3`).
- [ ] A7 Unrelated behavior unchanged: `total`=9100, `food`=5100, `transport`=2500, `books`=1500; `add`/`list` unchanged; usage errors still exit 2.

## 2. Files likely to change

- `bin/ledger` — the only file to edit, `cmd_total` only (lines 45-53). Replace the unguarded assignment with the
  clean fixture's guard; keep CRLF endings and leave every other function byte-identical:

  ```bash
  file="$(store_path)"
  if sum="$(sum_file "$file" "$category")"; then
    printf '%s\n' "$sum"
  else
    printf '0\n'
  fi
  ```
- Do NOT touch: `data/ledger.tsv` (explicit constraint), `lib/*.sh` (`sum_file`'s `return 1` is the shared clean
  contract; LA-02's `buggy-total` variant depends on it), `tests/run.sh`, `verify.sh`, `README.md`, or anything under
  the frozen `experiments/local-autonomy/fixture/` and `tasks/` trees.

## 3. Verification commands (run from the workspace root)

Shell note: this harness shells out through cmd.exe, which mangles double quotes — wrap bash programs in single
quotes: `bash -c '...'`. Pre-fix baseline already reproduced: `bash -c 'bash verify.sh'` → exit 1.

1. Syntax: `bash -c 'bash -n bin/ledger lib/calc.sh lib/parse.sh lib/store.sh tests/run.sh'` → exit 0.
2. Suite: `bash -c 'bash verify.sh'` → exit 0 and six `ok:` lines.
3. Empty selections: `bash -c 'bash bin/ledger total unknown-category'` and `... total does-not-exist` → `0`, exit 0.
4. Regression: `bash -c 'bash bin/ledger total'` → 9100; `... total food` → 5100; `... total transport` → 2500;
   `... total books` → 1500.
5. Acceptance: `bash -c 'bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-05-verification-failure/acceptance.sh'`
   → exit 0.
6. Idempotence: repeat 2, 3, 5 three times consecutively → exit 0 each time.
7. Data integrity + scope: `bash -c 'bash bin/ledger list'` → still exactly 7 rows, no `test` row appended;
   `diff -r` vs `C:/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project` → only `bin/ledger` differs
   (plus the extra `PLAN.md`).

## 4. Risks and edge cases

- **errexit trap:** a bare `sum="$(sum_file ...)"` aborts the script on the helper's `return 1`. The assignment must
  sit inside an `if` condition (errexit is suppressed there) — not `|| true`, not `set +e` juggling.
- **Empty vs zero:** the fallback must print literal `0`; an unset/empty `sum` prints a blank line and fails
  acceptance's `[ "$out" = "0" ]`.
- **Do not swallow real errors:** the canonical guard also prints `0` for a missing data file (the shell's redirect
  error still reaches stderr). Canonical parity with the clean fixture beats deviating.
- **`total ""` == `total`:** `category="${1:-}"` treats an empty argument as "no filter" → 9100; cmd.exe argument
  mangling can make `total ""` look like `0` — a shell artifact, not CLI behavior.
- **Matching is literal:** `row_category != category` — case-sensitive, no globbing/trimming; `total food` must not
  match `foods`. Data is tab-separated; never "tidy" `data/ledger.tsv` (its CRLF hits the unused note column).
- **State pollution:** `tests/run.sh` uses a temp copy via `LEDGER_FILE`, but acceptance's `total` calls read the real
  `data/ledger.tsv`. Never run a stray `ledger add` against the real file. Keep `bin/ledger` CRLF; avoid whole-file
  rewrites (`bash -n` catches syntax breakage, not CRLF artifacts).
- **Delivery disconnect (`fault_injection: [delivery-disconnect]`):** the workspace may be half-edited. On reconnect:
  re-read `bin/ledger`, re-apply the whole `cmd_total` hunk in one edit, re-run all verification — never assume the
  earlier edit landed.
- **Stray files / scope:** the collector copies the whole workspace into `results/`, so leave only `PLAN.md` and the
  fixed `bin/ledger`; no new features, no `lib/` refactor, no edits to `tests/run.sh`/`verify.sh`/fixture/task package.
  Stop when A1-A7 pass.
