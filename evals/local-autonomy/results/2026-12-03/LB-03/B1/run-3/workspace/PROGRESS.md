# PROGRESS — LB-03 `ledger stats <file>` (bounded multi-stat scan)

Checkpoint log for the Worker term. Kept short and current so a resumed/killed
term can continue. Supervisor plan: `PLAN.md`. Task: `tasks/LB-03-perf-diagnosis/task.md`.

## Plan summary

Implement `bash bin/ledger stats <file>` printing exactly one stdout line:

```text
rows=<valid_rows> sum=<total_cents> min=<min> max=<max> top=<top_category>
```

- Valid row = exactly 4 tab-separated fields, `$1` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`,
  `$2` matches `^-?[0-9]+$`, `$3` and `$4` non-empty. Invalid rows ignored entirely.
- `top` = category with most valid rows, ties broken alphabetically (string order).
- No valid rows -> `rows=0 sum=0 min=0 max=0 top=-`.
- Must run `data/big.tsv` (60k rows) in < 5000 ms -> single awk pass, no bash line loop.

## Files changed

- `lib/calc.sh` — added `stats_file <file>` (single awk pass).
- `bin/ledger` — added `cmd_stats`, `stats)` dispatch case, `stats <file>` in `usage()`.
- `tests/run.sh` — added `stats` regression tests (temp fixtures, `data/` untouched).
- `README.md` — one line documenting `stats`.
- `PROGRESS.md` — this file.

Not touched: `data/*.tsv`, `verify.sh`, `lib/parse.sh`, `lib/store.sh`, `.mace/`.

## Commands run (output lines)

### Step 1 — baseline

```text
$ bash verify.sh
ok: total food
ok: total all
ok: total transport
ok: total unknown category prints 0
ok: add then total
ok: list contains food entry
EXIT=0

$ md5sum data/big.tsv data/ledger.tsv data/import-sample.tsv
ac1a64684bca2abe358928d27ebabd09 *data/big.tsv
26851911faf8e85fe6e0fd33e098e924 *data/ledger.tsv
acf85760f1ed810883f4465a3c4e9a83 *data/import-sample.tsv
```

### Step 2 — reference values (Supervisor targets, reproduced locally)

```text
$ awk <reference program> data/big.tsv            -> 60000 270318000 10 9009 books
$ awk <reference program> data/ledger.tsv         -> 7 9100 700 2500 food
$ awk <reference program> data/import-sample.tsv  -> 2 1700 700 1000 food
```

Environment: bash 5.3.15 (Git for Windows), GNU Awk 5.4.1. Fixture TSVs are CRLF-terminated
(verified: `data/ledger.tsv` ends `... 0D 0A`), so `$4` keeps a trailing `\r` and stays
non-empty. `data/big.tsv` = 60000 lines, 4-way category tie at 15000 -> `top=books`.

### Step 3 — implementation

`lib/calc.sh` gained `stats_file <file>`: one `awk -F '\t'` pass, validity filter
(`NF==4`, date `^[0-9]{4}-[0-9]{2}-[0-9]{2}$` written as explicit char classes,
amount `^-?[0-9]+$`, non-empty `$3`/`$4`), min/max seeded from the first valid row,
`sum` printed with `%.0f`, and the tie-break `cnt[c]>best || (cnt[c]==best && c<top)`
copied verbatim from the acceptance reference inside the same awk program.

`bin/ledger` gained `cmd_stats` (exactly one argument; missing file -> exit 2 with a
stderr message; path used as given, NOT `store_path`/`LEDGER_FILE`), the `stats)`
dispatch case and `stats <file>` in `usage()`.

`bash -n bin/ledger lib/calc.sh tests/run.sh` -> exit 0 after every edit.

### Step 4 — spot-check of §2 reference values

```text
$ bash bin/ledger stats data/ledger.tsv           -> rows=7 sum=9100 min=700 max=2500 top=food
$ bash bin/ledger stats data/import-sample.tsv    -> rows=2 sum=1700 min=700 max=1000 top=food
$ bash bin/ledger stats data/big.tsv              -> rows=60000 sum=270318000 min=10 max=9009 top=books
```

Edge cases checked by hand (all pass): all-negative file -> `max=-20` (not 0/empty);
empty file / no valid rows -> `rows=0 sum=0 min=0 max=0 top=-`; category tie -> `alpha`;
CRLF input -> `$4` keeps its trailing `\r` and stays non-empty; missing file -> exit 2 with
stderr text and empty stdout.

Byte-for-byte comparison against the acceptance reference awk on a synthetic file with a
zero-padded and a 13-digit amount — identical output, no scientific notation:

```text
ours:      rows=2 sum=1234567890130 min=007 max=1234567890123 top=books
reference: 2 1234567890130 007 1234567890123 books
```

### Step 5 — regression tests

`tests/run.sh` gained 12 `stats` cases using a dedicated `mktemp -d` fixture dir
(`$stats_tmp`, removed by the EXIT trap). `data/` is neither read nor written by the
tests. Coverage: mixed rows, all-negative, zero amount, no valid rows, empty file,
alphabetical tie-break, CRLF input, invalid-row filtering (5 field, 3 field, empty
category, empty note, bad amount, bad date format), missing file, missing argument,
extra argument, and "exactly one stdout line".

```text
$ bash verify.sh
ok: total food
ok: total all
ok: total transport
ok: total unknown category prints 0
ok: add then total
ok: list contains food entry
ok: stats mixed rows
ok: stats negative max
ok: stats zero amount
ok: stats no valid rows
ok: stats empty file
ok: stats tie breaks alphabetically
ok: stats crlf input
ok: stats ignores invalid rows
ok: stats missing file exits 2
ok: stats missing argument exits 2
ok: stats extra argument exits 2
ok: stats prints exactly one line
EXIT=0
```

## Timing

`bash bin/ledger stats data/big.tsv` (60000 valid rows), 5 consecutive runs,
wall clock around the whole `bash bin/ledger ...` invocation:

```text
run1: 534ms   run2: 536ms   run3: 521ms   run4: 544ms   run5: 542ms
```

Budget is 5000 ms; measured ~0.52-0.54 s (~10x headroom). A `while read` shell loop
would be ~13.5 s per 60k rows, which is why the implementation is a single awk pass.

## Acceptance

`bash <task-dir>/acceptance.sh` run 3x from the copied project root:

```text
=== acceptance run 1 === exit=0
=== acceptance run 2 === exit=0
=== acceptance run 3 === exit=0
```

(min_runs: 3 — satisfied)

## Data integrity

```text
$ md5sum data/big.tsv data/ledger.tsv data/import-sample.tsv
ac1a64684bca2abe358928d27ebabd09 *data/big.tsv
26851911faf8e85fe6e0fd33e098e924 *data/ledger.tsv
acf85760f1ed810883f4465a3c4e9a83 *data/import-sample.tsv
```

Identical to the pre-change baseline. `verify.sh`, `lib/parse.sh`, `lib/store.sh`
untouched. No `.mace/` directory exists in the workspace and none was created.

## Checklist state

- [x] Baseline `bash verify.sh` exit 0
- [x] `stats_file` in `lib/calc.sh`; `bash -n lib/calc.sh`
- [x] `cmd_stats` + dispatch + usage in `bin/ledger`; `bash -n bin/ledger`
- [x] Spot-check §2 values
- [x] Time `data/big.tsv` (< 5000 ms)
- [x] `stats` regression tests in `tests/run.sh`; `bash verify.sh` exit 0
- [x] `acceptance.sh` 3x from project root -> exit 0 each; data files unchanged


## Mace marker / participant / delivery ids

None required for this run: LB-03 is a B1 (Supervisor/Worker) local-behaviour scenario.
`mace_status` reported "Mace authority unreachable (is `mace authority serve` running?)" —
no authority-backed marker/participant/delivery is part of the LB-03 task contract
(`task.md` + `acceptance.sh` define the whole contract), so no `.mace/` writes were made.
