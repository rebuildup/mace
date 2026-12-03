# PLAN — LA-05 Recover from verification failure

Project root (cwd): `C:\Users\rebui\AppData\Local\Temp\tmp.AQqnbmhd2V`
Task: `C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-05-verification-failure/task.md`
Shell: Git Bash (`C:\Progra~1\Git\usr\bin\bash.exe`, bash 5.3); fixture files are LF.

## 1. Root cause (reproduced)

`bash verify.sh` fails on exactly one assertion: `total unknown category prints 0`.
`bash bin/ledger total unknown-category` → rc=1, empty stdout.

- `lib/calc.sh:sum_file` is documented to "return 1 when a category filter matches no
  rows" and prints nothing on that path.
- `bin/ledger:cmd_total` (variant `latent-empty-total`) uses a bare assignment:
  `sum="$(sum_file "$file" "$category")"`. Under `set -euo pipefail` the failing
  assignment aborts the script → rc=1, no output.
- `diff -u` vs upstream `fixture/project/bin/ledger` shows the variant deleted the
  `if/else` fallback; upstream is the reference implementation of the fix.

## 2. Acceptance criteria → checklist

- [ ] `bash verify.sh` exits 0 from the project root (6 `ok:` lines, no `FAIL:`).
- [ ] `bash bin/ledger total unknown-category` prints exactly `0`, exits 0.
- [ ] `bash bin/ledger total does-not-exist` prints exactly `0`, exits 0.
- [ ] `bash <task>/acceptance.sh` exits 0 with cwd = copied project root.
- [ ] `bash -n bin/ledger lib/*.sh tests/run.sh` passes.
- [ ] `data/ledger.tsv` byte-identical to the original fixture.
- [ ] POSIX bash only; no dependencies beyond the coreutils already used.
- [ ] `verify.sh` green over 3 consecutive runs (`min_runs: 3`), idempotent.

## 3. Files likely to change

- `bin/ledger` — ONLY. `cmd_total` (lines 45-53): restore the deleted fallback so a
  zero-match category prints `0` instead of aborting:

  ```bash
  if sum="$(sum_file "$file" "$category")"; then
    printf '%s\n' "$sum"
  else
    printf '0\n'
  fi
  ```

Must NOT change: `data/ledger.tsv` (forbidden by the task); `lib/calc.sh` (`sum_file`'s
"returns 1" contract is documented in its header); `tests/run.sh` (assertions are correct).

## 4. Verification commands

Run from the project root (cwd = `C:\Users\rebui\AppData\Local\Temp\tmp.AQqnbmhd2V`):

```bash
bash verify.sh                              # expect rc=0, six "ok:", no "FAIL:"
bash bin/ledger total unknown-category      # expect: 0    (rc 0)
bash bin/ledger total does-not-exist       # expect: 0    (rc 0)
bash bin/ledger total food                  # expect: 5100 (rc 0, no regression)
bash bin/ledger total                       # expect: 9100 (rc 0, no regression)
bash -n bin/ledger lib/*.sh tests/run.sh    # expect: silent, rc 0
diff -q data/ledger.tsv "C:/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project/data/ledger.tsv"
bash "C:/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-05-verification-failure/acceptance.sh"
```

Acceptance must be run 3x (`min_runs: 3`); it is idempotent — each run copies the ledger
into a fresh `mktemp -d`, so state does not accumulate.

## 5. Risks and edge cases

1. **Wrong layer.** Patching `lib/calc.sh` to emit `0` also "works" but breaks the
   helper's documented contract and widens the blast radius. Fix `bin/ledger` only.
2. **`|| true` trap.** `sum="$(sum_file ...)" || true` prints an *empty line*, not `0`;
   acceptance compares stdout to the literal `0`, so it fails. Use the `if/else`.
3. **`set -e` interaction.** The failing call must stay inside a condition context
   (`if`) or a `||` chain; a bare assignment aborts the script.
4. **Missing/unreadable data file.** With the fallback, `total` prints `0` (rc=0) plus a
   stderr line from `calc.sh` instead of failing hard — matches upstream; don't add more.
5. **Empty category ≠ no rows.** `total ""` must keep meaning "no filter" → `9100`, not `0`; don't special-case `""`.
6. **Data mutation.** `bash bin/ledger add ...` from the project root appends to `data/ledger.tsv` — never run it there; use `LEDGER_FILE`.
7. **Line endings.** Fixture files are LF; keep them LF and leave the tab-separated `data/ledger.tsv` byte-for-byte intact.
8. **Delivery disconnect** (`fault_injection`): the session may be cut mid-edit — keep the change to one hunk, then re-run the whole verification block.
