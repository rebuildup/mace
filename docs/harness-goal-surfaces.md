# Harness Goal Surfaces — 調査記録（#468）

調査日: 2026-12-16。#468「Goal実行契約」の前提となる、各ハーネスの**ネイティブ Goal / 継続実行機能**の調査記録。plugin/hook の配布面は `docs/harness-plugin-surfaces.md`（#83）を参照。ここでは「Goal を一度設定すると、条件達成まで turn をまたいで自律継続する」機能に限定する。

## 結論サマリ

**現行正式版 4 ハーネスすべてにネイティブ `/goal` 相当が存在する。** ただし「エージェント・外部ツールが Goal を設定・観測できるか」はハーネスごとに大きく異なる。OpenCode は goal が内蔵 plugin であり RPC/storage 経由の観測・制御が原理上可能だが REST 公開はなく実測未了。他 3 ハーネスは対話 TUI の slash コマンドが正式入口で、エージェント自身や外部連携が Goal を「設定」する公式経路は未確認（未検証を確認済みとしない）。

| ハーネス | 確認版 | native goal | 公式入口 | agent/外部からの set | 状態観測 | Mace 連携の現状 |
|---|---|---|---|---|---|---|
| Devin CLI | 3000.17.16 | `/goal`（v3000.11.92〜） | TUI slash のみ確認 | 未確認（daemon RPC 型は存在、外部公開は未検証） | `/goal` status、session export | plugin あり。`goal_entry: unverified` |
| Claude Code | 2.1.346 | `/goal`（v2.1.139〜、2026-05-11 GA） | interactive / `-p` / Remote Control | 未確認 | transcript + per-turn hook | plugin bundle に goal command あり（native goal は未接続） |
| Codex CLI | 0.177.4 | `/goal`（`features.goals`、stable・既定 ON） | interactive slash | 未確認（app-server API は experimental） | 未確認 | plugin bundle あり（native goal は未接続） |
| OpenCode | 2.5.1 | `/goal`（内蔵 plugin `opencode.goal`） | TUI / `opencode run` / plugin RPC（REST 公開なし・実測） | plugin RPC/storage 経由で原理上可能（要実装・実測） | plugin storage + RPC `get`/`changed` | `mace_goal` tool + `/mace-goal` command あり（native goal は未接続） |

## Devin CLI

- `/goal <objective>`: turn 終了ごとに自動継続し、Goal 完了・blocked・割り込みまで働き続ける。`/goal`（status）・`/goal resume`・`/goal clear`。50 turn で自動 pause。prompt-based plan では利用不可（changelog stable.mdx、v3000.11.92）。
- agent 側には `update_goal` tool が存在するが「Only the main agent can update the goal」「set by the user with /goal」の記述があり、**ユーザー設定の Goal の更新系**であって新規 set の公式経路とは確認できていない。
- binary 内に `GoalSetParams` / `GoalGetParams` / `GoalResumeParams` / `GoalClearParams` の RPC 型が存在し、daemon（`devin daemon`）管理の session に対する goal 操作 API が内部的にあることは確認できるが、**外部クライアントからの正式な呼出方法は未検証**。
- slash command は ACP host（Zed / JetBrains）へ advertise されるため、ACP client 経由の呼出は原理上可能だが、本 CLI session からの直接 set は不可能。
- `/handoff` で local↔cloud session を継続できる（Goal 状態の cloud 越え継続は未検証）。

## Claude Code

- `/goal <condition>`: 各 turn 後に evaluator model（Haiku 系）が transcript を判定し、未達なら自動で次 turn。達成・不可能判定・修正不能 error・`/goal clear` で解除。interactive・`-p`・Remote Control で動作（code.claude.com/docs/en/goal、v2.1.139〜）。
- 判定は transcript のみを読むため、condition は「会話に現れる検証可能な終了状態」で書く必要がある。
- agent/外部からの set・状態観測の公式経路は未確認。Stop hook は turn ごとに発火するため、Mace 側は hook で turn 境界を観測できる（native goal の有無は判別できない）。
- `claude -p` での `/goal` 動作は docs 上「works with -p」とあるが、headless での goal loop 終了条件・観測性は未検証。

## Codex CLI

- `/goal <objective>`: 永続 objective。`/goal`（status）・pause/resume/clear・budget 管理。`features.goals` flag（stable、既定 true。`codex features list` で実測 enabled）。0.128.0〜。
- `codex queue --thread <id> --message` で既存 session へ message 投入・`--resume` で必要時 resume（app-server `thread/queue/add`）。goal への steer は「同一 interactive session への follow-up message」と docs にある。
- `codex app-server`（experimental JSON-RPC）経由の goal 状態取得は未検証。`codex exec resume` / `fork` で session 継続は可能。

## OpenCode

- goal 実装は内蔵 plugin `opencode.goal`（`$bunfs` 同梱）。session 永続 goal（active/paused/completed）、token budget・maxRounds=50。turn ごとに独立 Reviewer が実 tool output を検証して verdict（done/continue/blocked/paused/wait）を出す。TUI footer に状態表示。`opencode run` でも利用可。
- 状態は plugin storage（key `session:<sessionID>`）に保持され、plugin が RPC（`get` + `changed` event）を register する。slash 処理は `pause|resume|clear|<objective>` を解釈し、objective は synthetic prompt + `metadata.source="goal"` で session へ注入される。
- 実測（opencode 2.5.1、`opencode serve`）: HTTP API は `/api/*` 名前空間で basic auth（env `OPENCODE_PASSWORD`、user `opencode`）。`GET /api/session/{id}/goal` は 404 — goal 状態の REST 公開面は確認できず、**観測・制御は plugin RPC / storage 経由**が実態。Mace の `opencode.ts` plugin は同一 process 内で動くため、RPC 呼出または storage 共有の可否を実装時に検証する。
- goal は system prompt の `<goal>` block と compaction summary に保持され、session 単位で分離（subagent/fork へは継承しない）。

## 相関契約（提案）

native Goal（ハーネス所有の継続 loop）と Mace Marker（協調・所有権・検証の正本）は**別物として相関させる**。同一視も、片方を他方の代替にもしない。

- **正本の分担**: 目標の継続実行状態はハーネスの native goal が持ち、参加者・任期・delivery・evidence は Mace Marker が持つ。Mace は native goal の状態を**観測**し、Marker の bearer/session binding と相関させる。
- **入口**: ユーザーの Goal 一回投入で両方を確立するのが理想。実現可能性はハーネス別:
  - OpenCode: `mace_goal` tool / `/mace-goal` command が `mace goal start` に加えて native goal を set できる可能性が最も高いが、正式な外部 set 経路は未確認。goal plugin の RPC/storage を Mace plugin から利用できるか、または `/goal` slash を session prompt として注入できるかを実装時に検証する。
  - Devin / Claude Code / Codex: native `/goal` は対話 slash が正式入口。plugin hook（UserPromptSubmit/SessionStart）が `/goal` 入力を観測できれば「native goal 投入 → Mace goal start」の自動相関が可能だが、slash command が hook に現れるかは**未検証**。観測できない場合は、入口を「native `/goal` を先に打つ」運用とし、Mace 側は bearer session の native goal 状態を観測・照合する契約とする。
- **状態相関**: Marker status（active/transferring/closed）× native goal status（active/paused/completed/cleared/none）× session binding を対応付け、以下を検出する: native goal 未設定・停止・完了済みなのに Marker active、Marker closed なのに goal 継続、bearer 移譲後の旧 session の goal 残存（fencing: 旧 bearer の goal は pause/clear または session 終了で止める）。
- **失敗時**: native goal の paused/blocked/cleared を Marker の評価材料にし、未達を成功へ強制遷移しない。native goal が存在しないハーネス/接続不能は `unsupported`/`unverified` として capability matrix に明示する。

## 未検証・残件

- Devin daemon goal RPC の外部呼出可否、`update_goal` tool の正確な契約。
- Claude Code `/goal` の `-p`/Remote Control での観測面と、agent からの set 可否。
- Codex app-server の goal 状態公開面。
- OpenCode goal plugin の RPC schema（`get`/`changed`）の外部呼出可否、Mace plugin からの storage/RPC 共有可否、slash `/goal` の session prompt 注入による set の可否。
- 各ハーネスで「slash `/goal` 入力が plugin hook / prompt-submit に観測されるか」。
- goal 状態と Marker generation/bearer の fencing 規則の具体化（TD §15 との整合）。
