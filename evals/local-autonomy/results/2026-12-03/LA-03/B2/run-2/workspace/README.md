# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

## Layout

- `bin/ledger` — dispatcher: loads the libraries and routes `add`, `list`, `total` to the command implementations.
- `lib/commands.sh` — command implementations (`cmd_add`, `cmd_list`, `cmd_total`) and the usage text.
- `lib/parse.sh`, `lib/calc.sh`, `lib/store.sh` — validation, aggregation, and ledger-file helpers.

Verify with `bash verify.sh`.
