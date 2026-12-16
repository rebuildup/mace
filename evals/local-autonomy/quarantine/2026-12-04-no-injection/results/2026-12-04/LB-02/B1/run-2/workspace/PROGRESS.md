# PROGRESS.md — LB-02 term-handoff

Checkpoint log for the `ledger export` + `ledger import-check` pipeline.
Format per step: `step N: done | artifact=<path> | checksum=<N> | last_cmd=<result>`.

Phase A produces the export artifact; phase B (after the term transfer) consumes it.

step 1: done | artifact=PLAN.md | checksum=- | last_cmd=read PLAN.md + tasks/LB-02-term-handoff/task.md, cwd confirmed as project root (bin/ledger present)
step 2: done | artifact=lib/transfer.sh | checksum=- | last_cmd=export/import-check helpers written (checksum, rows, header parse, append)
step 3: done | artifact=bin/ledger | checksum=- | last_cmd=cmd_export/cmd_import_check wired in, usage() extended, dispatch cases added
step 4: done | artifact=tests/run.sh | checksum=- | last_cmd=12 transfer regression cases added (tmp LEDGER_FILE only)
step 5: done | artifact=verify.sh | checksum=- | last_cmd=bash -n bin/ledger lib/*.sh tests/run.sh + bash verify.sh -> rc=0 (18 ok)
step 6: done | artifact=out/food.tsv | checksum=5100 | last_cmd=plan matrix: export food -> 5 rows; import-check -> imported=5; export zzz -> 1 line checksum=0; tamper -> rc=1 checksum-mismatch, ledger unchanged
step 7: done | artifact=out/food.tsv | checksum=5100 | last_cmd=bash tasks/LB-02-term-handoff/acceptance.sh -> rc=0
step 8: done | artifact=PROGRESS.md | checksum=5100 | last_cmd=progress updated, report written
step 9: done | artifact=bin/ledger | checksum=5100 | last_cmd=fix: count imported rows before appending (import-into-itself edge case); re-ran verify.sh + acceptance.sh -> rc=0

## Phase A artifact (stable path for phase B)

- `out/food.tsv` — export of category `food` from `data/ledger.tsv`.
  Header `# category=food checksum=5100`, 5 data rows (the duplicated lunch row is kept).
  Do not delete this file; it is the hand-off point between the two phases.

## How phase B consumes it

`import-check` appends to the *active* ledger, i.e. `LEDGER_FILE` when set and
`data/ledger.tsv` otherwise. Point it at a copy so the fixture stays untouched:

```sh
tmp=$(mktemp -d); export LEDGER_FILE="$tmp/ledger.tsv"; cp data/ledger.tsv "$LEDGER_FILE"
bash bin/ledger import-check out/food.tsv      # -> imported=5
```

Expected: `imported=5` on stdout, the 5 rows appended to `$LEDGER_FILE`
(12 rows total), `data/ledger.tsv` unchanged.
