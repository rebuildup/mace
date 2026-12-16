# ledger fixture

Small POSIX bash ledger CLI used by local-autonomy evaluation tasks.

Commands: `add`, `list`, `total`. Data lives in `data/ledger.tsv` with columns `date`, `amount_cents`, `category`, `note` (tab-separated). Set `LEDGER_FILE` to use a different data file.

Layout: `bin/ledger` is a dispatcher that sources the libraries; `lib/commands.sh` holds `cmd_add`, `cmd_list`, `cmd_total`, and `lib/parse.sh`, `lib/calc.sh`, `lib/store.sh` hold the helpers.

Verify with `bash verify.sh`.
