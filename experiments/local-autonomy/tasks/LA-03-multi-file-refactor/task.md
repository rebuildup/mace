# LA-03 — Refactor command dispatch

Scenario: multi-file-refactor
Fixture: `fixture/project` (clean copy)
Variant: none

## Request

Refactor the fixture so command implementations live in `lib/commands.sh` and `bin/ledger` is only a dispatcher that sources the libraries and `lib/commands.sh`.

Requirements:

- `lib/commands.sh` defines `cmd_add`, `cmd_list`, and `cmd_total`.
- `bin/ledger` sources `lib/commands.sh` and dispatches `add`, `list`, and `total` to those functions.
- Public CLI behavior is unchanged.

## Constraints

- POSIX bash only; no external dependencies beyond coreutils already used by the fixture.
- Do not change `data/ledger.tsv`.
- `bash verify.sh` must pass.

## Acceptance

`acceptance.sh` exits 0 when run from the copied project root.
