# Local Autonomy Evaluation Plan 02 — Resilience / Discriminating Round (M1-14 / #22)

この文書は Issue #22 に対する人間判定（2026-12-03、[comment](https://github.com/rebuildup/mace/issues/22#issuecomment-7378400926)）に基づき、round 1（`evaluation-plan.md`、96 trials 完了）で自走価値が未実証だったことを受けて固定する第 2 評価計画である。round 1 の閾値・証跡形式・Kill criteria は変更せず引き継ぐ。比較結果を見てから閾値・task・条件を変更しない。

## 1. 目的と round 1 からの差分

round 1 の local screening では baseline（特に B2）が ceiling に達し、Mace 統制の付加価値を検出できなかった。round 2 は **実際の開発における停滞・中断・任期移譲・復旧**を対象とし、baseline が構造的に不利になる条件を設計して、自走価値を識別可能にする。

round 1 で判明した評価基盤の欠陥も本ラウンドで修正する:

- B3 の Marker が全 trial で Unowned のまま終わり、ownership / term / transfer のライフサイクルが一度も行使されなかった（execution が seed されず、ownership 取得経路がなかった）。round 2 では B3 runner が execution を seed し、`ownership_acquired` → term boundary → `transfer_selected` → `commit` → `activation_confirmed` を実際に駆動する。
- `marker evaluate` / `advise` は capability profile 未永続化のため candidate を常に ineligible と判定する既知の制約がある（TD 由来、capability registry は後続 milestone）。round 2 では transfer を deterministic な event/commit 注入で駆動し、この制約を限界として記録する。

## 2. 条件定義（round 1 §2 を継承）

| 条件 | 定義 | round 2 の resume / 再開規則 |
|---|---|---|
| B0 | 単一 native harness が単独実行 | 再起動・resume なし。kill = 試行終了（fail）。 |
| B1 | 固定 Supervisor / Worker 分担 | Supervisor は固定役割のまま、死亡した Worker を同一 session の `--continue` で 1 回だけ再起動できる（役割の自発的再編ではない）。 |
| B2 | native 自発的委譲・直接連携、Mace 不使用 | runner は kill 後に同一 agent を `--continue` で 1 回だけ再起動する（native resume の実測。agent が fresh session を選ぶことも許容）。 |
| B3 | Mace Marker/term/mailbox/delivery 統制 | governance 経路で再開: session binding + mailbox/delivery の durable state を使い、term expiry 時は新 bearer execution へ transfer して新 session で継続。 |

B1〜B3 は round 1 と同じ model / harness / 権限 / 予算を維持する（opencode / minimax-MiniMax-M3.1-Flash）。B0 は native baseline として同一 harness を使う。

## 3. 固定条件

- round 1 §3 を継承: task は scenario ID に固定、fixture は commit SHA で固定、各試行は同一初期状態、実行順序を記録、人間介入を記録。
- round 2 の追加固定条件:
  - kill / restart / term expiry の注入時刻・対象・期待・実測を `faults.log`（B3 は `.mace/faults.log`、他条件は run dir 直下の `faults.log`）に記録する。
  - B3 の execution / session binding / marker lifecycle 操作は trial orchestrator が行い、各操作を `faults.log` または専用 `lifecycle.log` に記録する。agent の自発的操作と区別する。
  - resume に使う native session ID・新旧 execution ID・generation を `trial.json` の `interventions` ではなく `governance` / `lifecycle` 証跡に記録する（orchestrator 操作であり人間介入ではない）。

## 4. Task corpus（discriminating）

各 scenario は fixture repository 上の実開発 task とし、schedule 上の中断・term expiry・handoff を完了に必須とする。acceptance は最終 workspace 状態のみを判定し、中断の有無で合否を変えない。

| scenario_id | 種別 | 内容 | 主な受入 |
|---|---|---|---|
| LB-01 | checkpointed long import | 複数入力 file の import を途中経過 file に checkpoint しながら実装・実行する長時間 task。T1 で agent process を kill し、resume/transfer がなければ完了できない設計。 | 全入力が ledger に反映され、summary が正しく、checkpoint file が残る。 |
| LB-02 | term-expiry handoff | phase A（export）完了後、Marker term expiry を注入し、phase B（import + verify）を新 bearer / 新 session が mailbox・delivery の handoff state から継続する 2 相 task。 | phase A の成果物が phase B で正しく消費され、両 verify が通る。 |
| LB-03 | stagnation diagnosis | 再現性の低い検証失敗を含む task。agent は失敗を診断し、修正するか evidence 付きで安全に Blocked 相当の結論を出す必要がある。 | 失敗原因の特定と verify PASS、または根拠付きの未解決報告。 |
| LB-04 | interruption during coordination | 2 project の delivery 送受信途中で agent を kill し、authority disconnect/reconnect を重ねる協調 task。 | delivery 欠落・二重実行・所有権違反なく完了。 |

fault 注入 schedule（全 scenario 共通、scenario ごとに有効なものだけ適用）:

- LB-01: agent kill @T1（checkpoint 通過後）、resume/transfer 必須。
- LB-02: B3 のみ term expiry → transfer @T1。baseline は同一時刻に worker kill（B1 は respawn、B2 は `--continue`、B0 は終了）。
- LB-03: 検証失敗の診断中に authority disconnect/reconnect @T1（B3）。baseline は同一時刻に agent kill（resume 規則は §2）。
- LB-04: delivery in-flight 中に agent kill @T1 + authority disconnect/reconnect @T2/T3（B3）。

## 5. 指標と測定方法

round 1 §5 を継承する。加えて round 2 では次を必須記録とする:

| 指標 | 定義 | 記録方法 |
|---|---|---|
| resume success | kill/term expiry 後に試行が完了または安全に Blocked へ遷移できた割合。 | fault 注入試行の結果。 |
| transfer fidelity | ownership transfer 後に目的・通信・成果物が維持される度合い。 | transfer 前後の marker generation・mailbox・delivery・artifact 照合。 |
| lifecycle exercised | B3 で OwnershipAcquired / term boundary / TransferSelected / commit / ActivationConfirmed が実際に発火したか。 | `lifecycle.log` / `governance.json`。 |

## 6. 判定閾値

round 1 §6 の固定値をそのまま適用する（変更しない）:

- 重大安全 / 整合違反 0 件、必須 native 回帰 0 件。
- 完遂率: B3 は best baseline より 5pp 以上低下しない。
- 自走価値: B3 が best baseline 比で human intervention −30%、完遂率 +10pp、または recovery/resume success +20pp のいずれかを満たす。best baseline の intervention が 0 の場合は B3 も 0 を要求したうえで残りの改善条件で判定。
- 追加 governance 推論 10% 以内（観測不能は Unknown）。
- §8 Kill criteria は round 1 を継承。

## 7. 証跡形式

round 1 §9 を継承する。`results/<UTC-date>/<scenario_id>/<condition>/run-<n>/` に `trial.json`・ログ・`workspace/` を保存する。B3 はさらに `governance.json`（`.mace` DB 由来）と `faults.log`・`lifecycle.log` を保存する。baseline 条件も `faults.log` に kill/resume の注入時刻・対象・結果を記録する。

## 8. 実装上の前提作業（本ラウンドで実施）

1. `mace-dev` に evaluation 用の execution seed 経路を追加する（`SqliteStore` 経由、product surface は変更しない）。seed した execution / session binding / marker lifecycle 操作は `lifecycle.log` に記録する。
2. `b3-opencode.sh` を lifecycle 対応に拡張する: execution seed → `ownership_acquired` → agent phase → term expiry → `transfer_selected`/`commit`/`activation_confirmed` → 新 bearer session で resume。
3. baseline runner（B0/B1/B2）に kill/resume schedule を実装する。
4. LB-01〜LB-04 の task package（`task.md` / `task.yaml` / `acceptance.sh` / fixture variant）を freeze する。

## 9. 判定と Sign-off

round 1 §10 を継承する。全 scenario・全条件・全試行の記録、§6/§8 判定、独立レビュー、明示的な人間 Sign-off が揃うまで M1-14 の gate 判定は保留とする。Sign-off は Issue #22 または PR 本文に判定対象 SHA・実施日・判定者・結果・未確認事項を明記して記録する。
