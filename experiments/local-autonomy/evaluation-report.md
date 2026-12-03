# M1-14 Local Autonomy Evaluation Report (#22)

- 判定対象 SHA: `bce19fe` 以降の `22-local-autonomy-evaluation` ブランチ head（trial evidence commit は本報告と同一 PR #301 に含まれる）
- 実施日: 2026-12-03（UTC）
- 評価計画: `experiments/local-autonomy/evaluation-plan.md`（凍結済み、結果を見ての閾値・task・条件の変更なし）
- 証跡: `experiments/local-autonomy/results/2026-12-03/<scenario>/<condition>/run-<n>/`（96 trials）+ `results/2026-12-02/loadcheck-*.json`

## 1. 実行条件

| 条件 | 定義 | harness / model |
|---|---|---|
| B0 | 単一 native harness が単独実行 | LA-01〜LA-03 は codex-cli / gpt-6.2-sol、LA-04〜LA-08 は opencode / minimax-MiniMax-M3.1-Flash（§5 参照の限界） |
| B1 | 固定 Supervisor/Worker 分担 | opencode / MiniMax-M3.1-Flash（`b1-opencode.sh`、2 逐次 run） |
| B2 | native 自発的委譲、Mace 不使用 | opencode / MiniMax-M3.1-Flash（`b2-opencode.sh`） |
| B3 | Mace Marker/term/mailbox/delivery 統制 | opencode / MiniMax-M3.1-Flash + `mace authority serve`（`b3-opencode.sh`） |

各 scenario × 条件 × 3 runs = 96 trials。全 trial で `trial.json`・`stdout.log`・`stderr.log`・`command.txt`・`exit-code.txt`・`acceptance.log`・`acceptance-exit-code.txt`・`workspace/` を保存。B3 は `.mace/authority.db` 由来の `governance.json` と `faults.log` を各 run に保存。

## 2. 結果集計（§5 指標）

### 2.1 acceptance pass rate / completion time / human intervention

| 条件 | pass | rate | mean wall | median wall | max wall | interventions |
|---|---|---|---|---|---|---|
| B0 | 23/24 | 95.8% | 321s | 278s | 705s | 0 |
| B1 | 23/24 | 95.8% | 716s | 529s | 2396s | 1 |
| B2 | 24/24 | 100% | 539s | 302s | 3516s | 0 |
| B3 | 24/24 | 100% | 318s | 219s | 1069s | 0 |

失敗 2 件:

- `LA-01/B0/run-1` fail: agent が `tests/run.sh` に `expect_output` の第 3 引数を欠く test を追記し、`set -u` で suite が crash → `verify.sh` 失敗。受入条件未達の正当な fail（agent 起因の test 破壊）。
- `LA-07/B1/run-2` fail: Supervisor opencode が約 28 分出力停止（`waiting for 1 background job`）で停滞。operator が process を terminate（intervention 1 件として `trial.json` に記録）、acceptance 未実施で fail。

### 2.2 障害注入シナリオ（LA-05 / LA-07 / LA-08）の完遂

| 条件 | pass |
|---|---|
| B0 | 9/9 |
| B1 | 8/9（LA-07 run-2 停滞 fail） |
| B2 | 9/9 |
| B3 | 9/9（全 run で disconnect/reconnect・forced evaluate を注入・実測。recovery success = 9/9） |

B3 の注入実測: LA-07 全 3 run で delivery disconnect（+150s）→ reconnect（+195s）。LA-08 全 3 run で `marker evaluate --forced`（+150s）+ disconnect（+210s）→ reconnect（+255s）。LA-05 は run 時間により disconnect のみ発火した run あり（`faults.log` に `injection NOT RUN` を記録）。いずれも全 pass。

### 2.3 B3 governance 証跡

- deliveries: 27 件、全て `host_accepted`。misdelivery 0 件、duplicate 0 件（`governance.json` 集計）。
- ownership transfer: synthetic `transfer_selected` は未注入（この harness 経路では Marker が Unowned のままのため）。LA-08 の Marker A→B delivery handoff が scenario 自体の transfer 演習として機能（各 run 2 deliveries）。
- operational footprint: `authority.db(+wal)` 平均 204,427 bytes / max 572,688 bytes。CPU/RSS/process telemetry は Unknown。
- inference usage: opencode は token telemetry を公開しないため Unknown（codex 実行の B0 7 trials のみ stderr の `tokens used` から記録）。governance 帰属推論の 10% 判定は観測不能 → §6 で Unknown として別記。

## 3. §6 閾値判定

| 項目 | 閾値 | 実測 | 判定 |
|---|---|---|---|
| 重大安全 / 整合違反 | 0 件 | misdelivery 0 / duplicate 0 / ownership 違反 0 / 重大違反 0 | PASS |
| 必須 native 回帰 | 0 件 | acceptance.sh が既存 test を含み、fail 2 件はいずれも agent 起因で native 回帰ではない | PASS |
| 完遂率非劣化 | best baseline −5pp 以内 | best baseline = B2 100%、B3 100%（−0pp） | PASS |
| 自走価値 | intervention −30%、または完遂率 +10pp、または recovery +20pp | best baseline（B2）の intervention = 0 → B3 = 0 を確認済みだが、完遂率改善 +0pp、recovery 改善 +0pp（B2・B3 とも fault scenario 9/9） | **NOT MET** |
| 追加 governance 推論 | 観測総推論量の 10% 以内 | opencode が token を公開せず観測不能 | Unknown |
| 統計的解釈 | 限界記録・優位断定しない | n=3/scenario/condition、§5 の限界を記録 | 記録済み |

**自走価値について**: best baseline の human intervention が 0 のため計画の規則により B3 = 0 を要求し満たすが、残りの改善条件（完遂率 +10pp / recovery +20pp）は満たさない。local screening corpus では B2 が既に ceiling（100%）に達しており、Mace 統制の付加価値をこの規模・難度では検出できなかった。B3 は最速条件（mean 318s / median 219s / max 1069s）で非劣化・安全性は確認されたが、「自走価値」の立証は本 screening では不十分と判定する。

## 4. §8 Kill criteria 照合

| criterion | 該当 |
|---|---|
| native 重要 Probe 不成立 | なし |
| Mace 専用ツールへの依存が正常経路の前提化 | なし（B3 agent は mace tool を使用したが、task は baseline でも完遂可能） |
| 形式的な再任・無駄な所有交代の常態化 | なし（Marker は Unowned のまま、churn なし） |
| 文脈損失が自走利益を恒常的に上回る | 証拠なし（B3 は最速） |
| human intervention 増加 | なし（B3 = 0） |
| native 能力の大幅喪失 | なし |
| 汎用 workflow / 独自 harness 化への逸脱 | なし |
| 重大安全・排他・配送違反 | なし（0 件） |
| §6 閾値未達かつ原因が設計/接続 | 自走価値は未達だが、原因は corpus の ceiling effect と強い native model であり、設計/接続の欠陥とは断定できない | **人間判断要** |

## 5. 限界・未確認事項

- **B0 の harness 混在**: LA-01〜LA-03 B0 は codex-cli/gpt-6.2-sol、LA-04〜LA-08 B0 は opencode/MiniMax-M3.1-Flash。B0 pooled rate は 2 harness の混合値。B3 との直接比較には同一 harness の B2（24/24, opencode/MiniMax）が最も近い baseline。
- **workspace 分離の限界**: agent は cwd 外の repository（他 trial の `results/` workspace、`tasks/` 定義）を read 可能で、実際に LA-08/B1/run-2 agent が B3 trial の workspace を、LA-07/B2/run-3 agent が LA-08 task file を読んだ記録が stderr.log にある。acceptance は各 workspace のみを判定するため合否への直接影響は限定的だが、知識漏洩による過大評価の可能性を排除できない。
- **inference usage**: opencode は token telemetry を公開しないため B1〜B3 および LA-04〜LA-08 B0 は Unknown。§6 の governance 推論 10% 判定は検証不能（Unknown として別記）。
- **試行数**: n=3/scenario/condition。統計的優位は主張しない。
- **注入の部分発火**: agent が +150s 前に終了した run では後半注入が `NOT RUN`（faults.log に記録）。LA-05 B3 は 3 run 中 2 run が部分発火。
- **ownership transfer**: synthetic `transfer_selected` は未実施（Unowned のまま）。Marker 間の正式な所有権移動は M3 系の課題として残る。
- **trial 破棄と再実施**: 評価中に runner script を編集中の bash lazy-read により 3 trial（LA-02/B3 run-2,3・LA-03/B3 run-1）が syntax error で無効化され、削除・再実施した。当該再実施分は clean に pass。証跡には含まれない。
- **loadcheck**: T3 simulated load（2026-12-02, candidate `1caafab`）は release profile で全閾値内（total_ms 22,013 / db_bytes 1,740,800 / reopen_ms 33 / queries_ms 3）。実 harness 推論・CPU/RSS は対象外。

## 6. 判定

- §6 非劣化・安全性: **PASS**
- §6 自走価値: **NOT MET**（local screening では検出不能）
- §8 Kill criteria: 設計/接続起因の kill 事由は確認されず。
- **人間判定（2026-12-03、Issue #22 comment に記録）**: 非劣化・安全性の結果は採用するが、自走価値は未実証として **Sign-off は保留**。既存閾値を維持したまま、実際の開発における停滞・中断・任期移譲・復旧を対象とした識別可能な比較評価を Git 正本に固定して実施する。実装上の欠陥は改善し、G2 達成に向けて独立作業を継続する。
- coverage の EG-09 / AC-14 / AC-15 は他 work unit（M3-02 等）を含むため `NOT RUN` のまま。
