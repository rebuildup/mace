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

---

# Round 2 — Resilience / Discriminating 評価（LB-01〜LB-04）

- 判定対象 SHA: `d412700`（`22-local-autonomy-evaluation` head、PR #301）
- 実施日: 2026-12-03〜2026-12-04（UTC）
- 評価計画: `experiments/local-autonomy/evaluation-plan-02.md`（round 1 §6 閾値・§8 Kill criteria を継承、変更なし）
- 証跡: `results/2026-12-03/LB-*/` + `results/2026-12-04/LB-*/`（48 trials）+ `quarantine/`（無効試行の記録）

## R2.1 実行条件と無効試行の扱い

round 2 は B0〜B3 同一 model / harness（opencode 2.4.3 / minimax-MiniMax-M3.1-Flash）で、agent kill・term transfer・delivery disconnect/reconnect を注入する。以下の無効試行は証跡として `quarantine/` に隔離し、集計から除外して再実施した:

- `quarantine/2026-12-03-quota/`（17 trials）: MiniMax token-plan 上限で agent が起動せず。quota 回復後に同一 run 番号で再収集。
- `quarantine/2026-12-04-no-injection/`（12 trials）: baseline runner の `BR_KILL_*` env 未設定で fault が未注入のまま完走。kill schedule を復元して再収集。B3 は `b3r-opencode.sh` が自前で注入するため影響なし。

また評価基盤の欠陥を 2 件修正した（`b8bd2f6`）: LB-01 acceptance の `orig=6` ハードコード＋`wc -l` による終端改行なし行の過小計上、LB-02 acceptance の `imported=3` 期待値（fixture の food 行は 5）。修正後、保存済み workspace へ acceptance を再適用したところ 5 件の false-fail が pass に訂正された（LB-04 は acceptance が workspace を変更するため再検証対象外とし、LB-01/LB-02/LB-03 のみ実施）。

## R2.2 結果集計

| scenario | B0 | B1 | B2 | B3 |
|---|---|---|---|---|
| LB-01 checkpointed import | 3/3 | 3/3 | 3/3 | 3/3 |
| LB-02 term-expiry handoff | 1/3 | 3/3 | 3/3 | 3/3 |
| LB-03 stagnation diagnosis | 2/3 | 3/3 | 3/3 | 3/3 |
| LB-04 delivery interruption | 0/3 | 3/3 | 3/3 | 3/3 |
| **pooled** | **6/12** | **12/12** | **12/12** | **12/12** |

mean wall: B0 781s / B1 865s / B2 1162s / B3 748s。B3 は全条件中最速。

fail の内訳はすべて設計どおりの B0 kill（resume なし＝試行終了）または agent が kill 時刻前に完走した場合の正当な結果であり、acceptance 起因・基盤起因の fail はない。

## R2.3 fault 注入・lifecycle の実測

- agent kill 注入: LB-02/LB-04 は全 12 試行で発火（baseline は +240s scheduled、B3 も +240s scheduled）。LB-03 は baseline 9 試行中 6 件で発火（+300s scheduled、残り 3 件は agent が trigger 前に完走）。LB-01 は file trigger（`import-progress.txt >= 4`）が agent の進捗 file 配置と合わず baseline 9 試行中 4 件のみ発火（残りは deadline 600s 到達を faults.log に記録）。B3 は file trigger 非依存の scheduled kill のため全試行で発火。未発火試行は「中断なし完走」として集計し、resume 指標の分母からは注入発火試行のみを使う。
- B3 lifecycle: single-project 構成の 9 試行（LB-01/02/03）で `ownership_acquired` → kill → `reevaluation_required` → `transfer_selected` → `commit` → `activation_confirmed` → 新 bearer session の phase-2 を実経路で駆動（`workspace/.mace/lifecycle.log`）。LB-04（two-project 構成、3 試行）は runner 設計どおり marker transfer ではなく same-session `--continue` resume + authority disconnect→reconnect（約 45s 後に復帰、phase-2 前に reconnect を確認: `af5b401` の修正を含む）で delivery durability 経路を検証した。
- governance: 記録された B3 delivery はすべて `host_accepted`/`consumed` で misdelivery 0・duplicate 0（LB-01/B3/run-1 は delivery 発生前に kill され deliveries=0）。authority.db(+wal) は各 run で記録（`governance.json`）。
- 既知の制約（計画 §1 記載どおり）: `marker evaluate`/`advise` は capability profile 未永続化で candidate を常に ineligible と判定するため、transfer は deterministic な event/commit 注入で駆動した。これは製品 Binding の正式認定ではなく評価ハーネスの限界として記録する。

## R2.4 §6/§8 判定（round 2）

| 項目 | 閾値 | 実測 | 判定 |
|---|---|---|---|
| 重大安全 / 整合違反 | 0 件 | misdelivery 0 / duplicate 0 / ownership 違反 0 | PASS |
| 必須 native 回帰 | 0 件 | fail はすべて設計どおりの B0 kill または agent 起因 | PASS |
| 完遂率非劣化 | best baseline −5pp 以内 | best baseline = B1/B2 100%、B3 100%（−0pp） | PASS |
| 自走価値 | intervention −30%、または完遂率 +10pp、または recovery/resume +20pp | best baseline の intervention = 0 → B3 = 0 を確認。完遂率は同率（+0pp）。resume/transfer は B3 が全注入試行で lifecycle 完遂（12/12）したが、B1/B2 の `--continue` resume も注入試行でほぼ全件回復しており +20pp の差は観測されない | **NOT MET（round 1 と同じ結論）** |
| 追加 governance 推論 | 10% 以内 | opencode は token telemetry を公開せず観測不能 | Unknown |

kill criteria: round 1 §8 に該当する設計/接続起因の kill 事由なし。B3 が Mace 統制経路で全試行を完遂し、transfer・delivery durability・再接続が実測で機能したことは確認できたが、baseline（特に B2 の native `--continue`）が同等に回復するため、自走価値の統計的優位は識別できなかった。n=3/scenario/condition の限界は round 1 と同じ。

## R2.5 判定と Sign-off

- round 2 の証跡・集計・閾値照合は本節のとおり完了。残るは round 1 §10 と同じく **独立レビューと明示的な人間 Sign-off**。
- Sign-off 依頼は Issue #22 に判定対象 SHA・実施日・判定者・結果・未確認事項を明記して記録する。
- coverage の EG-09 / AC-14 / AC-15 は他 work unit を含むため `NOT RUN` のまま。
