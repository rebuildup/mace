# Local Autonomy Evaluation（M1-14 / #22）

Issue #22（M1-14: Local Autonomy EvaluationとM1成立ゲート）の証跡置き場である。B0〜B3 の比較評価、local screening の task corpus、T3 simulated load の計測結果をここに記録する。

## 構成

| パス | 内容 |
|---|---|
| `evaluation-plan.md` | B0〜B3 比較を開始する前に固定した評価計画。閾値・task corpus・Kill criteria・証跡形式の正本。 |
| `tasks/` | LA-01〜LA-08（凍結 corpus）と LB-01〜LB-04（resilience 補助 suite）の task package。各 scenario は clean project または variant から `tasks/run.sh` で workspace を組み立て、`acceptance.sh` で合否を判定する。 |
| `fixture/` | task が使う clean project と scenario variant。variant は clean project への overlay。 |
| `scripts/collect-trial.sh` | B0〜B3 試行を assemble・実行・acceptance 判定し、`trial.json` とログを `results/` に記録する collector。 |
| `scripts/b1-codex.sh` / `scripts/b1-opencode.sh` | B1 固定 Supervisor/Worker 分担 runner（計画を先に PLAN.md へ書かせ、Worker が実装）。 |
| `scripts/b3-opencode.sh` | B3 Mace 統制 runner。workspace 内で `mace authority serve` を起動し、marker/participant を登録したうえで `opencode run --standalone` を実行する。 |
| `scripts/br-opencode.sh` | LB suite の B0/B1/B2 resilience runner。`BR_KILL_AT`（秒）または `BR_KILL_FILE`+`BR_KILL_LINES`（checkpoint file trigger、`BR_KILL_TIMEOUT` を期限）で agent process を kill し、B1 は supervisor が worker を `--continue` で再開、B2 は同一 session を `--continue` で再開、B0 は再開なしで走り切る。 |
| `scripts/b3r-opencode.sh` | LB suite の B3 resilience runner。`execseed` で execution/marker/session を seed し、`MACE_B3R_KILL_AT` / `MACE_B3R_KILL_FILE`+`MACE_B3R_KILL_LINES`（`MACE_B3R_KILL_TIMEOUT` を期限）で kill → `marker reevaluate` → ownership transfer → 新 bearer session で phase 2。two-project では kill と同時に delivery disconnect/reconnect。 |
| `scripts/self-test.sh` | collector の smoke test。一時 results root で LA-01/B0 と LA-08/B3 を記録し、必須ファイルと two-project workspace を確認する。 |
| `results/` | loadcheck と B0〜B3 試行の証跡。 |

## 現在の状態

- `evaluation-plan.md` は固定済み。比較結果を見て閾値・task・条件を変更しない。
- LA-01〜LA-08 の task corpus を `tasks/` と `fixture/` に freeze した。各 scenario は clean project または variant から `tasks/run.sh` で workspace を組み立て、`acceptance.sh` で合否を判定する。
- `loadcheck` による T3 simulated authority-store load の計測を `results/2026-12-02/` に保存した。release profile は全不変条件を満たし、total_ms 22,013 / db_bytes 1,740,800 / reopen_ms 33 / queries_ms 3。debug profile は診断用で total_ms 50,399 / db_bytes 1,744,896。
- B0〜B3 の実タスク試行を `results/2026-12-03/` に 96 trials 記録した（8 scenario × 4 条件 × 3 runs）。結果と §6/§8 判定は `evaluation-report.md` を参照（同文書は #22 Sign-off まで本 tree に含めない）。B3 は best baseline（B2）と同等の完遂率・0 件の整合違反だが、自走価値の閾値は local screening では未達。M1-14 の gate 判定は独立レビューと人間 Sign-off 待ち。
- R2/resilience の証跡を `results/2026-12-03/LB-01..LB-04/` と `results/2026-12-04/` に、quota/no-injection で quarantine した試行を `quarantine/` に保存した。`workspace/**/data/big.tsv` は fixture（`fixture/variants/big-data/data/big.tsv`）と sha256 一致の複製であるため、容量削減のため workspace snapshot から除外した。証跡内の stderr.log に残っていた credential は `experiments/native-binding/scripts/redact-file.sh` で `[REDACTED]` 化済み。LB-04 の agent 生成 `workspace/out/backup/` は guard の temporary-names 規則（`backup` token 禁止）に抵触し、PLAN.md / NOTES.md が同 path を参照するため rename もできず、内容が ledger TSV の複製であることから当該 directory のみ除外した（5 run 分。参照関係は各 workspace の PLAN.md / NOTES.md に残る）。
- LA corpus は agent の途中 kill / term transfer / delivery durability を直接誘発できないため、補助 suite `LB-01〜LB-04`（local-behavior）を追加した。`tasks/LB-*` + `fixture/variants/big-data|bulk-import` + runner `scripts/br-opencode.sh`（B0/B1/B2 resilience: タイマまたは checkpoint file trigger で agent process を kill し、resume 方針に応じて再開）と `scripts/b3r-opencode.sh`（B3 resilience: `execseed` で execution/marker/session を authority.db に seed し、kill 後に `marker reevaluate` → ownership transfer → 新 bearer session で phase 2 を実行。two-project では delivery disconnect/reconnect も注入）。
- EG-09(local)、AC-14、AC-15 の coverage は他 work unit を含むため `NOT RUN` のまま。
- M1-14 の成立には、全試行の記録・閾値判定・Kill criteria 判定・独立レビュー・明示的な人間 Sign-off が必要。

## loadcheck の再現

```sh
# debug profile（診断用）
mise x rust@1.100.1 -- cargo run -p mace-dev --bin loadcheck -- \
  --candidate-sha <sha> \
  --out evals/local-autonomy/results/<UTC-date>/loadcheck-100-markers-1000-participants.debug.json

# release profile（acceptance 計測）
mise x rust@1.100.1 -- cargo run --release -p mace-dev --bin loadcheck -- \
  --candidate-sha <sha> \
  --out evals/local-autonomy/results/<UTC-date>/loadcheck-100-markers-1000-participants.release.json
```

既定値は TD §23 の初期負荷形状（100 Marker / 1000 simulated Participant、10 executions/marker、1 delivery/marker、1 mailbox/marker）である。`loadcheck` は T3 simulated authority-store load であり、B0〜B3 の製品価値比較や実 harness 推論を証明しない。

## B0〜B3 試行の記録

`evaluation-plan.md` §9 の証跡形式に合わせ、`scripts/collect-trial.sh` が frozen task を assemble し、指定コマンドを workspace で実行して `acceptance.sh` を評価する。

```bash
bash evals/local-autonomy/scripts/collect-trial.sh \
  --scenario LA-01 --condition B3 --run 1 \
  --harness codex-cli --harness-version 0.172.0 --model gpt-6.2-sol \
  -- <harness command...>
```

`--harness` / `--harness-version` / `--model` / `--inference-usage` / `--condition-note` で `trial.json` の対応 field を記入できる。未指定は `TODO` / `Unknown` のまま残る。

出力は `results/<UTC-date>/<scenario_id>/<condition>/run-<n>/` に `trial.json`、`command.txt`、`stdout.log`、`stderr.log`、`exit-code.txt`、`acceptance.log`、`acceptance-exit-code.txt`、`workspace/` を保存する。`trial.json` は skeleton であり、inference / transfer / recovery は operator が実測に基づき記入する。`result` は `acceptance.sh` が同じ workspace で exit 0 のときだけ `pass` になる。

### B3 runner の前提

`b3-opencode.sh` は試行ごとに `<workspace>/.mace/authority.db` へ authority を立て、endpoint を `<workspace>/.mace/authority.json` に書く。opencode plugin（`~/.config/opencode/plugins/mace.ts`、正本は `crates/mace-cli/assets/opencode/mace.ts`）が `mace_status` / `mace_send` / `mace_await` / `mace_complete` を提供する。`--standalone` で private server を立てるため、plugin は試行ごとの `MACE_ENDPOINT` / `.mace` を解決する（共有 background service では server 側の cwd/env が使われ endpoint を解決できない）。plugin が古い場合は `mace plugin install --harness opencode` で更新する。LA-08 は `two-project` 引数で Marker A/B・participant A/B・coordinator を登録し、handoff を delivery 経由にする。

障害注入（evaluation-plan §4）は scenario に応じて runner が自動適用し、`<workspace>/.mace/faults.log` に注入時刻・対象・結果を記録する。LA-05/LA-07 は agent 開始 +150s で authority を停止し +45s 後に再起動（delivery disconnect/reconnect）。LA-08 は +150s で両 Marker に `marker evaluate --forced`（term reevaluation、read-only）、+210s で disconnect/reconnect を行う。ownership transfer の合成 `transfer_selected` は注入しない（この harness 経路では Marker が Unowned のままのため。Marker A→B の delivery handoff が scenario 自体の transfer 演習）。offset は `MACE_B3_INJECT_T1` / `T2` / `DOWN`（秒）、`MACE_B3_INJECT=0` で無効化。agent が最初の offset 前に終了した場合は `injection NOT RUN` を faults.log に記録する。
