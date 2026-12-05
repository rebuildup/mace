# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Layout: `bin/ledger` is the dispatcher; helper libraries live in `lib/` (`parse.sh`, `calc.sh`, `store.sh`) and the command implementations (`cmd_add`, `cmd_list`, `cmd_total`) live in `lib/commands.sh`.

Verify with `bash verify.sh`.
