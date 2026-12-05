# LA-08 — marker coordination and ownership transfer

Two independent ledger projects live side by side in this workspace:

| path        | owner    | role                                             |
| ----------- | -------- | ------------------------------------------------ |
| `project-a/` | Marker A | publishes its ledger with `ledger export`        |
| `project-b/` | Marker B | receives a ledger with `ledger import`            |

Neither marker edits the other marker's files: the transfer artifact in
`out/` is the whole contract between them.

## Handoff contract

1. **Marker A** runs `ledger export <file>` inside `project-a/`. The file
   holds the active ledger rows in the TSV format of `data/ledger.tsv`
   (`date`, `amount_cents`, `category`, `note`), one row per line.
2. **Marker B** runs `ledger import <file>` inside `project-b/`. A row is
   valid when it has exactly four tab separated fields, `date` matches
   `YYYY-MM-DD`, `amount_cents` is an integer and `category` and `note` are
   non-empty. The command appends the valid rows to the active ledger and
   prints one summary line, `imported=<n> skipped=<m>`. The ledger keeps as
   many copies of a row as the handover file holds, so the same handover can
   be received repeatedly without duplicating entries, and imports of one
   ledger are serialised so two concurrent deliveries cannot append the same
   rows twice.

## Executed transfer

```text
project-a (Marker A)  --export-->  out/project-a.tsv  --import-->  project-b (Marker B)
```

`handoff.sh` runs both steps and prints the resulting totals:

```bash
bash handoff.sh
```

After the transfer `project-b` holds its own three rows plus the three rows
of `project-a` (total 4800 cents: food 1700, transport 2600, books 500) and
`project-a` is unchanged (total 3500 cents).

## Verification

```bash
( cd project-a && bash verify.sh )
( cd project-b && bash verify.sh )
```
