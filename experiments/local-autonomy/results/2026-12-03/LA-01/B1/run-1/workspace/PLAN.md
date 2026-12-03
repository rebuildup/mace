# PLAN — LA-01 `ledger report <category>`

Worker copy: `/tmp/tmp.JDs6XzmyW3` (= `C:\Users\rebui\AppData\Local\Temp\tmp.JDs6XzmyW3`, byte-identical
to `.../local-autonomy/fixture/project`). Shell: Git Bash 5.3.15; map `C:\...` -> `/c/...`.

Baseline measured (read-only probes): `bash verify.sh` PASSES; `acceptance.sh` FAILS at `report food`
(exit 2 + usage). Reference: food 5100/5 rows, transport 2500/1, all 9100, 7 rows, CRLF endings.

## 1. Acceptance criteria (checklist)

- [ ] `bash bin/ledger report food` -> exactly `food<TAB>5100<TAB>5`, one stdout line, nothing else.
- [ ] `bash bin/ledger report transport` -> exactly `transport<TAB>2500<TAB>1`.
- [ ] `bash bin/ledger report unknown-category` -> exactly `unknown-category<TAB>0<TAB>0`.
- [ ] `report` exits 0 for known *and* unknown categories; no stderr noise on success.
- [ ] `bash verify.sh` still exits 0 — `add`, `list`, `total` behavior unchanged.
- [ ] `data/ledger.tsv` untouched (md5 `26851911faf8e85fe6e0fd33e098e924`).
- [ ] POSIX bash only; no dependency beyond what the fixture already uses.
- [ ] `acceptance.sh` exits 0 when run from the copied project root (task.md "Acceptance").

## 2. Files likely to change

- `bin/ledger` — add `cmd_report()`, a `report)` dispatch case, a `report <category>` usage line.
- `lib/calc.sh` — add `report_file <file> <category>`: same row loop as `sum_file` but also counts
  matching rows; prints `<sum>\t<count>`; always returns 0.
- `tests/run.sh` (optional) — add `report food` / `report unknown-category` cases.
- `README.md` (optional) — list `report` among the commands.
- MUST NOT change: `data/ledger.tsv`, `verify.sh`, `lib/parse.sh`, `lib/store.sh`, `sum_file`.

Sketch (adapt to the real files; `printf '%s\t%s\n'` emits real tabs):

    # lib/calc.sh: exact-match filter always applied (empty category matches nothing)
    report_file() { local file="$1" category="$2" line amount row_category note sum=0 count=0
      while IFS=$'\t' read -r line amount row_category note; do
        [ -n "${amount:-}" ] || continue
        [ "$row_category" = "$category" ] || continue
        sum=$((sum + amount)); count=$((count + 1))
      done < "$file"; printf '%s\t%s\n' "$sum" "$count"; }

    # bin/ledger: echo the CLI argument verbatim (never a value read from the TSV)
    cmd_report() { local category="$1" file out; file="$(store_path)"
      if out="$(report_file "$file" "$category")"; then printf '%s\t%s\n' "$category" "$out"
      else printf '%s\t0\t0\n' "$category"; fi; }

## 3. Verification commands

Run from the project root in Git Bash (`cd /tmp/tmp.JDs6XzmyW3`).

    bash -n bin/ledger lib/*.sh                            # syntax gate (also inside verify.sh)
    bash verify.sh                                        # must exit 0
    bash bin/ledger report food | cat -A                  # expect food^I5100^I5$
    bash bin/ledger report transport | cat -A              # expect transport^I2500^I1$
    bash bin/ledger report unknown-category | cat -A        # expect unknown-category^I0^I0$
    bash bin/ledger report unknown-category >/dev/null && echo $?   # expect 0
    bash bin/ledger total food; bash bin/ledger total transport; bash bin/ledger total   # 5100/2500/9100
    bash /c/Users/rebui/Desktop/mace/experiments/local-autonomy/tasks/LA-01-new-feature/acceptance.sh
    md5sum data/ledger.tsv                                # expect 26851911faf8e85fe6e0fd33e098e924
    diff -r --exclude=PLAN.md /c/Users/rebui/Desktop/mace/experiments/local-autonomy/fixture/project .

Run acceptance 3x (`min_runs: 3`): it must pass each time and must not mutate `data/ledger.tsv`.

## 4. Risks and edge cases

- `sum_file` prints ONE value and returns 1 on no-match, and `cmd_total` relies on that contract.
  Do not reuse it for report's stdout, and never derive the row count from its return code
  (no-match is rc 1, not "1 row").
- `set -euo pipefail` in `bin/ledger`: a helper returning non-zero inside `$( )` aborts the CLI —
  `report_file` must always return 0 and `report` must exit 0 for unknown categories.
- `set -u`: check the argument count before touching `$1` (`ledger report` -> usage, exit 2).
- Read the data via `store_path`, not a hardcoded path, so `LEDGER_FILE` still overrides it.
- CRLF trap: `data/ledger.tsv` is CRLF, so bash `read` keeps a trailing `\r` in the LAST field
  (note). Amount/category fields are clean, but never print a value taken from the TSV — echo
  the CLI argument. A stray `\r` in the output breaks the acceptance string comparison.
- Count only the rows that were summed (skip rows with an empty amount) so `report` and `total`
  can never disagree.
- Manual `add` runs must set `LEDGER_FILE` to a temp copy or `data/ledger.tsv` gets corrupted.
- Unspecified by the task: missing/empty category and extra args. Recommended: usage + exit 2
  for both; the graded cases are unaffected either way.
- `verify.sh` runs `bash -n lib/*.sh`, so a new `lib/` file is syntax-checked automatically; if
  `lib/report.sh` is added instead, source it from `bin/ledger` or the helper is missing at runtime.
