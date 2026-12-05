# Fixture variants

`fixture/project` is the clean ledger project. Variants overlay selected files onto that project to create a scenario's initial state.

| Variant | Purpose |
|---|---|
| `buggy-total` | `lib/calc.sh` ignores the category filter, so `ledger total <category>` is wrong. Used by LA-02. |
| `latent-empty-total` | `bin/ledger` lacks the empty-category fallback, so `ledger total <unknown>` fails. Used by LA-05. |
| `coordination-a` | `data/ledger.tsv` with project A rows. Used by LA-08 project-a. |
| `coordination-b` | `data/ledger.tsv` with project B rows. Used by LA-08 project-b. |

Variants contain only the files that differ from `fixture/project`.
