# Binding Contract Mapping (M0-07 / Issue #8)

Technical Design v1.0 Final §5.5 の Invocation routing と §5 契約面（Invocation / Identity / Observation / Delivery / Wake / Quiescence / Authority / Recovery）を、各 harness の実測ネイティブ機構へ対応付ける。対応が conditional / unverified の面は成立条件を併記する。根拠は `../results/` の一次証跡と `capability-matrix.yaml`。

## 契約面サマリ

| 契約面 | claude-code 2.1.332 | codex 0.172.0 | acp-claude-agent 0.113.0 | opencode 2.4.2/2.3.2 |
|---|---|---|---|---|
| Invocation | stream-json + Agent tool / SendMessage（verified: A-03） | app-server turn + multi_agent_v2 spawn_agent/collab（verified: A-01/A-03） | ACP session/prompt（verified） | run --format json / serve API prompt（verified） |
| Identity | session_id/uuid/msg_id（verified: A-01） | thread/turn/item ID（verified: A-01） | sessionId + update 内 messageId（verified: A-01） | ses_/msg_/prt_ ID（verified: A-01） |
| Observation | stream-json 全イベント（verified: A-05） | turn/item/subAgentActivity notifications（verified: A-05） | session/update push + stopReason（verified: A-05） | step_* イベント + message timestamps（verified: A-05/A-07） |
| Delivery | SendMessage / Agent tool 結果（verified: A-03） | collabAgentToolCall wait + subAgentActivity 相関（verified: A-03） | Task/TaskOutput 非同期相関（verified: A-03） | subagent background-result sessionID 相関（verified: A-03） |
| Wake | --resume session_id（verified: A-06） | --thread-id resume / thread resume（verified: A-06） | session/load（verified: A-06） | --session / session 再開（verified: A-06） |
| Quiescence | interrupt control_request（verified: A-08/A-09） | turn/interrupt → status=interrupted（verified: A-08/A-09） | session/cancel → stopReason=cancelled（verified: A-08/A-09） | interrupt API → aborted/interrupted（verified: A-08/A-09） |
| Authority | --permission-mode/--tools/--restricted（verified: A-10） | approval=never + readOnly 実効拒否 fail-closed（verified: A-10） | session/set_mode + request_permission（verified: A-10） | permissions toolset 除外（conditional: A-10、隔離 profile 前提） |
| Recovery | session 永続化 + --resume 照合（verified: A-12） | thread 永続化 + resume 照合、remote-control daemon 継続（verified: A-12） | session/load 切断後照合（verified: A-12） | server 側 outcome 照合（verified: A-12） |

## §5.5 invocation.request 対応の評価

Binding が必要とするのは「正式なネイティブ拡張境界からの呼び出し取得 → invocation_id/親 Execution/対象・委譲内容の永続化 → 権限検証 → prepare/start → delivery.submit」。

- **claude-code**: Hooks（PreToolUse 等）と Agent tool/SendMessage が正式境界。Hooks は tool 呼出の同期介入点、Agent tool は委譲呼出点。invocation 取得・双方向結果返却ともに実測済み（A-03/A-08/A-10）。
- **codex**: app-server の turn/item/subAgentActivity 通知が観測境界。multi_agent_v2（config [features] で有効化）による内部 sub-agent 委譲・権限（approval=never+readOnly fail-closed）・取消・resume・排他を OpenRouter provider 経由で実測（#5、PR #104）。委譲先は codex 内部 thread であり異種ハーネスではない点に注意。Mace 連携面は v0.0.2 の codex plugin hook（SessionStart/UserPromptSubmit/Stop notify）。
- **acp-claude-agent**: ACP session/prompt + session/update + session/cancel が標準化された観測/制御境界。subagent は Task/TaskOutput の非同期相関で実測（A-03 verified）。session/load による切断後照合も verified（A-12）。
- **opencode**: serve HTTP API が session/prompt/model/interrupt/message の全操作を構造化提供。subagent は sessionID 相関の background-result で双方向交換を実測。A-10 は隔離 profile 前提の conditional。

## 深いネイティブ協調の成立評価（Concept 優先要件）

「2 独立ハーネス間で深いネイティブ協調」の最有力ペア:

1. **claude-code ↔ opencode**: claude-code の Agent tool/SendMessage（委譲・双方向）と opencode の serve API/subagent（委譲・外部実行・切断耐性）が補完的。A-02/03/06/08/09/12 は双方 verified、A-10 は claude-code verified / opencode conditional（隔離前提）。
2. **claude-code ↔ acp-claude-agent**: ACP は標準化境界として session/load・cancel・set_mode・Task/TaskOutput 相関を提供し、主要契約面は verified に到達。claude-code と同一 agent 実装（claude-agent-acp 経由）のため独立性は劣る。

→ **claude-code + opencode が M0 の深い接続ペアとして最も証跡が揃う**。ただし最終判定は #8 human sign-off。

### Mace Native Delivery Loop による異種協調の実測（2026-11-30、v0.0.2）

上記ペアを含む契約面の上に、Mace 自身の delivery loop（#110、ADR-0009）を載せた実機実証を実施した（`../results/2026-11-30/XH-03〜07/`）。claude-code originator → opencode worker 間で submit→host/binding 自動遷移→plugin native wait→実タスク実行→consumed→`reply_to` 相関 native_reply→session bind→resume 想起→term 境界 transfer→generation fencing を単一 run（XH-07）で完結。契約面の verified 評価と独立に、**製品レベルの異種ハーネス協調経路が実在する**ことの一次証跡である。

## 残存リスク

- opencode A-10: グローバル `allow *` 共存環境では権限制約が無効化される。Mace 側で harness 設定を制御できる前提条件の明文化が必要。
- opencode A-04: background job 含有 turn での完了通知ハングが1回観測。foreground turn 限定なら polling で機械判定可能。
- codex A-11: Advisory 構造化出力は未検証（#7 は claude-code 対象）。他契約面は verified。
