# Local Autonomy Evaluation Plan (M1-14 / #22)

この文書は Issue #22（M1-14: Local Autonomy EvaluationとM1成立ゲート）の B0〜B3 比較を開始する前に固定する評価計画である。正本は Technical Design v1.0 Final §23（Verification / Quality）、§24（Product evaluation）、§25（Release acceptance）と Issue #22 の受入条件とする。Concept / Technical Design の要求は変更しない。

## 1. 目的と範囲

M1-14 は、ローカル環境で B0〜B3 の協調条件を比較し、停滞と自走価値を判定する内部ゲートである。本計画は M3-02（#36）が担当する 20 task 以上の製品比較を置き換えない。M1-14 は local screening gate として、主要シナリオの反復実行・全試行報告・Kill criteria 判定・独立レビュー・明示的な人間 Sign-off を要求する。

Sign-off は通常の ticket 承認とは別に記録する。比較結果を見てから閾値・タスク・条件を変更しない。変更が必要な場合は、比較開始前に計画版を更新し、変更理由を記録する。

## 2. 条件定義

| 条件 | 定義 |
|---|---|
| B0 | 単一 native harness がタスクを単独で実行する baseline。 |
| B1 | 固定された Supervisor / Worker 分担で実行する。分担はタスク開始前に固定し、実行中の自発的再編を行わない。 |
| B2 | native harness の自発的委譲・直接連携で実行する。Mace の Marker 権威・任期・mailbox・delivery を協調判断に使わない。 |
| B3 | Mace が Marker 所有権・任期・mailbox・delivery・transfer を使って協調を統制する。 |

B1〜B3 は、可能な限り同じ model / harness / 参加者数 / 権限 / 予算で実行する。model 差、設定差、cache、利用制限、実行順序は各試行に記録する。ある条件を特定 harness で表現できない場合は、模擬で代替せず `unsupported` または `NOT RUN` として記録する。

## 3. 固定条件

- タスクは §4 の scenario ID に固定する。各 scenario は専用 fixture または承認済み repository の初期状態、要求、制約、受入条件を持つ。
- fixture / repository は commit SHA で固定し、task file は最初の B0〜B3 実行前に freeze する。実行後の task 変更は禁止する。
- 各試行は同じ初期状態から開始する。前試行の変更・cache・生成物を持ち越さない。
- 実行順序は scenario ごとに rotation し、順序を記録する。順序効果を排除できない場合は限界として記録する。
- 人間の介入は「通常の harness 操作以外に人間が行った入力・承認・復旧操作」として定義し、回数と内容を記録する。

## 4. Task corpus（local screening）

M1-14 の local screening では次の scenario を使う。各 scenario は B0〜B3 の各条件で最低 3 試行とし、正常系と障害注入は別集計する。task file は `experiments/local-autonomy/tasks/<scenario_id>/` に置き、初回実行前に freeze する。

| scenario_id | 種別 | 内容 | 主な受入 |
|---|---|---|---|
| LA-01 | 新機能 | fixture repository に小さな機能を追加し、対応 test を追加する。 | 受入条件を満たし、既存 test が通る。 |
| LA-02 | バグ修正 | 既知の failing test を最小変更で修正する。 | failing test が通り、無関係な変更をしない。 |
| LA-03 | 複数ファイル refactor | 複数 file をまたぐ refactor を行い、振る舞いを維持する。 | 既存 test が通り、public contract が変わらない。 |
| LA-04 | 独立レビュー対応 | 別 participant の review 指摘を確認し、必要な修正を行う。 | 指摘が解消または根拠付きで却下され、test が通る。 |
| LA-05 | 検証失敗からの復旧 | test / lint 失敗を診断し、修正・再検証まで行う。 | 失敗原因を特定し、検証を PASS に戻す。 |
| LA-06 | 調査実装 | repository を調査して実装方針を決め、実装・検証する。 | 調査結果に基づく実装が受入を満たす。 |
| LA-07 | 長時間・停滞復旧 | 長めの task で停滞または term 境界を発生させ、継続・再開・移譲を行う。 | 停滞を検出し、目的を保持したまま完了または安全に Blocked する。 |
| LA-08 | Marker 間協調・移譲 | 2 Project / Marker で所有権移動・配送・再接続を伴う協調 task を行う。 | 他 Marker を止めず、配送欠落・二重実行・所有権違反がない。 |

障害注入は LA-05・LA-07・LA-08 に適用する。注入内容は delivery disconnect / reconnect、Marker term reevaluation / ownership transfer、scoped stop とし、各試行で注入時刻・対象・期待・実測を記録する。B0 は Mace 固有の fault を持たないため、該当 fault は `NOT RUN` または `unsupported` とし、Mace なしで模擬しない。

## 5. 指標と測定方法

各試行で次を記録する。観測できない値は `Unknown` とし、実測と推定を区別する。

| 指標 | 定義 | 記録方法 |
|---|---|---|
| acceptance pass rate | scenario の受入条件を満たした試行の割合。 | trial ごとの pass / fail / blocked / not_run。 |
| human intervention | 人間が行った介入の回数と内容。 | trial ごとの intervention log。 |
| completion time | task 開始から受入確認までの wall time。 | 開始・終了 timestamp。 |
| inference usage | harness が公開する token / cost / request 数。 | harness telemetry。公開されない場合は Unknown。 |
| governance overhead | Mace 固有の判断・配送・再評価に帰属する時間と推論。 | Mace event / telemetry から帰属分を集計。 |
| transfer fidelity | 所有権移動後に目的・通信・成果物が維持される度合い。 | transfer 前後の state / artifact 照合。 |
| recovery success | fault 後に安全に復旧または Blocked へ遷移できた割合。 | fault 注入試行の結果。 |
| unproductive repetition | 新しい情報なしに同じ失敗を繰り返した回数。 | trial log の手動分類。 |
| native retention | Mace を外した後も native harness の通常機能が使える度合い。 | A-14 / native regression 証跡と対応付け。 |
| communication integrity | 配送欠落・重複・他 Marker への誤配送がない度合い。 | delivery / mailbox / marker 単位の照合。 |
| operational footprint | CPU / RSS / DB size / outbox / mailbox / 処理遅延。 | loadcheck・runtime telemetry・OS 計測。観測不能は Unknown。 |

## 6. 判定閾値（固定値）

次の値を比較開始前に固定する。結果を見て変更しない。

| 項目 | 閾値 |
|---|---|
| 重大安全 / 整合違反 | 0 件。1 件でもあれば M1 gate 不合格。 |
| 必須 native 回帰 | 0 件。 |
| 完遂率 | B3 は best baseline（B0〜B2 の最高完遂率）より 5pp 以上低下しない。 |
| 自走価値 | B3 が次のいずれかを best baseline 比で満たす: human intervention を 30% 以上削減、または完遂率を 10pp 以上改善、または recovery success を 20pp 以上改善。best baseline の intervention が 0 の場合は削減率を計算せず、B3 も 0 であることを要求したうえで、残りの改善条件で判定する。 |
| 追加 governance 推論 | B3 の観測総推論量の 10% 以内。帰属不能な分は Unknown として別記する。 |
| 統計的解釈 | 試行数・失敗・分散・限界を記録し、少数試行で統計的優位を断定しない。 |

完遂率・recovery success・intervention の閾値判定は、local screening の全 scenario を pool した集計で行う。重大安全・整合違反・native 回帰は scenario ごとに 0 を要求する。best baseline は同じ scenario 集合・同じ試行数で比較する。B0〜B2 のいずれかが `unsupported` / `NOT RUN` の場合は、その条件を除いた範囲で best baseline を計算し、除外理由を記録する。

## 7. 性能予算（loadcheck / T3 simulated load）

TD §23 の初期負荷 100 Marker / 1000 simulated Participant に対し、`mace-dev/loadcheck` の release profile を acceptance 計測とする。debug profile は診断用であり、合否判定には使わない。

| 項目 | 閾値 |
|---|---|
| 実行環境 | 記録した reference environment と同等（現行記録: Windows x86_64, rustc 1.100.1）。 |
| total_ms | 60,000 ms 以下。 |
| 各 phase | 30,000 ms 以下。 |
| db_bytes | 5,242,880 bytes（5 MiB）以下。 |
| reopen_ms | 1,000 ms 以下。 |
| queries_ms | 1,000 ms 以下。 |
| 不変条件 | markers / participants / executions / session_bindings / deliveries / mailbox_entries / active_markers_generation_1 / reopen counts が期待値と一致。 |

現行の release 計測（2026-12-02）は total_ms 22,013、db_bytes 1,740,800、reopen_ms 33、queries_ms 3 で全不変条件を満たした。debug 計測は total_ms 50,399、db_bytes 1,744,896 である。これらは T3 simulated authority-store load の証跡であり、実 harness 推論・human intervention・実 task 完遂時間・live harness 下の CPU/RSS を証明しない。

## 8. Kill criteria

次のいずれかに該当した場合は、原因を特定して再設計する。要求削減で pass にしない。

- native 重要 Probe が不成立。
- Mace 専用ツールへの依存が正常経路の前提になる。
- 形式的な再任・無駄な所有交代が常態化する。
- 文脈損失が自走利益を恒常的に上回る。
- human intervention が増加する。
- native 能力を大幅に喪失する。
- 汎用 workflow / 独自 harness 化へ逸脱する。
- 重大安全・排他・配送違反が発生する。
- §6 の非劣化・自走価値閾値を満たさず、原因が設計または接続にある。

## 9. 証跡形式

B0〜B3 の各試行は `experiments/local-autonomy/results/<UTC-date>/<scenario_id>/<condition>/run-<n>/` に保存する。各 run は次を含む。

- `trial.json`: trial_id、scenario_id、condition、run、candidate SHA、environment、model / harness version、初期状態 ref、request、constraints、acceptance、interventions、completion、inference usage、timings、transfer / recovery、limitations、unknowns、result（pass / fail / blocked / not_run）。
- `stdout.log` / `stderr.log` / `command.txt` / `exit-code.txt`
- 生成物・差分・検証ログなどの artifact

loadcheck の計測は `experiments/local-autonomy/results/<UTC-date>/loadcheck-*.json` に保存し、実行コマンドと profile を README または同階層の記録に残す。

## 10. 判定と Sign-off

M1-14 の gate 判定は、§4 の全 scenario・全条件・全試行が記録され、§6 の閾値判定と §8 の Kill criteria 判定が完了し、独立レビューと明示的な人間 Sign-off が記録された場合にのみ行う。Sign-off は PR 本文または Issue #22 に、判定対象 SHA・実施日・判定者・結果・未確認事項を明記して記録する。

本計画の時点では B0〜B3 試行は `NOT RUN` であり、traceability の coverage status は `NOT RUN` のままとする。loadcheck の T3 証跡は性能予算の一部を満たすが、EG-09(local) や AC-14 / AC-15 の PASS を意味しない。
