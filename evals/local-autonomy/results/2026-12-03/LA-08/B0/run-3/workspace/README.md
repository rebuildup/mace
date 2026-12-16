# LA-08 — Handoff workspace

Two independent ledger projects and one transfer between them.

| Project | Marker | Commands |
|---|---|---|
| `project-a/` | Marker A | `add`, `list`, `total`, `export <file>` |
| `project-b/` | Marker B | `add`, `list`, `total`, `import <file>` |

Each marker owns its own project: A never writes into `project-b/` and B never
writes into `project-a/`. The two halves of the contract talk through the
artifact `out/project-a.tsv`, which lives outside both projects.

## The contract

1. **Export (Marker A).** `cd project-a && bash bin/ledger export ../out/project-a.tsv`
   writes the active ledger rows to the destination in the same TSV format as
   `data/ledger.tsv` (`date`, `amount_cents`, `category`, `note`). The ledger
   is only read, so A keeps its own data. The destination directory is created
   when it does not exist, and the destination is written through a temporary
   file, so an interrupted export leaves no half written artifact behind.

2. **Import (Marker B).** `cd project-b && bash bin/ledger import ../out/project-a.tsv`
   merges the valid rows of the artifact into B's ledger and prints exactly one
   summary line:

   ```text
   imported=<valid_row_count> skipped=<invalid_row_count>
   ```

   A row is valid only when it has exactly four tab-separated fields, `date`
   matches `YYYY-MM-DD`, `amount_cents` is an integer, and `category` and
   `note` are non-empty. Invalid rows are skipped and counted. A file that
   cannot be read is an error: the command exits non-zero and the ledger is
   left unchanged.

3. **Transfer.** `bash handoff.sh` runs both halves in order and prints the
   resulting totals.

## Replaying the transfer

`imported` counts the valid rows the file offers, not only the rows that were
new to the ledger. A valid row that B already holds is accepted but not
appended a second time, so the transfer is idempotent: running `handoff.sh`
again reports the same `imported=<n> skipped=<m>` and B keeps exactly one copy
of every row.

## Checks

```sh
( cd project-a && bash verify.sh )
( cd project-b && bash verify.sh )
```
