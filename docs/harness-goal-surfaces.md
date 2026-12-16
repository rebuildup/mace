# Harness Goal Surfaces — 調査記録（#468）

調査日: 2026-12-16。#468「Goal実行契約」の前提となる、各ハーネスの**ネイティブ Goal / 継続実行機能**の調査記録。plugin/hook の配布面は `docs/harness-plugin-surfaces.md`（#83）を参照。ここでは「Goal を一度設定すると、条件達成まで turn をまたいで自律継続する」機能に限定する。

## 結論サマリ

**現行正式版 4 ハーネスすべてにネイティブ `/goal` 相当が存在する。** 「エージェント・外部ツールが Goal を設定できるか」はハーネスと session 形態で異なる。**Devin は ACP client 保有 session で `session/prompt` "/goal" による set を実測確認**したが、通常の TUI session は排他 lock で外部から触れない。OpenCode は goal が内蔵 plugin で RPC/storage 経由の制御が原理上可能（実測未了）。Claude Code / Codex は対話 slash が入口で agent/外部 set は未確認。

| ハーネス | 確認版 | native goal | 公式入口 | agent/外部からの set | 状態観測 | Mace 連携の現状 |
|---|---|---|---|---|---|---|
| Devin CLI | 3000.17.16 | `/goal`（v3000.11.92〜） | TUI slash / **ACP `session/prompt` "/goal …"（実測）** | **ACP 保有 session のみ可（実測）**。TUI session は排他 lock で不可 | ACP prompt 応答・`/goal` status | plugin あり。`goal_entry: unverified` |
| Claude Code | 2.1.346 | `/goal`（v2.1.139〜、2026-05-11 GA） | interactive / `-p` / Remote Control | 未確認 | transcript + per-turn hook | plugin bundle に goal command あり（native goal は未接続） |
| Codex CLI | 0.177.4 | `/goal`（`features.goals`、stable・既定 ON） | interactive slash | 未確認（app-server API は experimental） | 未確認 | plugin bundle あり（native goal は未接続） |
| OpenCode | 2.5.1 | `/goal`（内蔵 plugin `opencode.goal`） | TUI / `opencode run` / **`POST /api/session/{id}/command`（実測）** | **可能（実測: `name:"goal"` command）** | command status 応答 + plugin RPC `get`/`changed` | `mace_goal` tool + `goal start` で native goal を arm（実装済み） |

## Devin CLI

- `/goal <objective>`: turn 終了ごとに自動継続し、Goal 完了・blocked・割り込みまで働き続ける。`/goal`（status）・`/goal resume`・`/goal clear`。50 turn で自動 pause。prompt-based plan では利用不可（changelog stable.mdx、v3000.11.92）。
- agent 側には `update_goal` tool があるが `UpdateGoalInput` は status/outcome 系 2 field のみで、**Goal の新規 set はできない**（"set by the user with /goal"）。
- **アーキテクチャ（実測）**: `devin` TUI は ACP client であり、agent は `devin acp --process-model=in-process` 子 process が ACP server として動く。goal 状態機械は `chisel_agent::goal`（status: running/paused/complete/cleared）にあり、`chisel_agent::acp_server::slash_commands` が `/goal` を処理する。
- **ACP 経路（実測・verified）**: `devin acp` の `session/new` で `availableCommands` に `goal`（hint `[<objective>|resume|clear]`）が advertise され、`session/prompt` に `/goal` を送ると goal command が実行され `agent_message_chunk` で応答が返る（"No goal set. Usage: …" を実測）。**ACP client が保有する session では native goal を正式に set/resume/clear/観測できる**。
- **TUI session の制約（実測）**: `session/load` は別 process が開いている session を `session_locked` で拒否する（"already open in another process"）。ユーザーが通常使う `devin` TUI session に対し、外部 ACP client からの goal set は**不可能**。daemon socket（`~/.local/share/devin/cli/daemon/daemon.sock`）は `devin acp --process-model=daemon` 用で、TUI の in-process session には関与しない。
- 結論: Devin の native goal 自動設定は **ACP 保有 session では verified、TUI session では unsupported**（正式な外部 set 経路なし）。TUI session での自動化には Devin CLI 側の新規 API（例: session 共有 attach、goal RPC 公開）が必要。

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
- **command API（実測・verified）**: `POST /api/session/{sessionID}/command` に `{"name":"goal","text":"<objective>"}` を送ると built-in `goal` command が実行される。`text:""` で status（`Goal active: …` / usage）を取得できることを実サーバで確認。goal plugin は `ctx.command.transform` で `goal` command を登録し、set 時に storage へ State を書き込み kickoff synthetic message を注入、以降は `experimental.idle` hook が turn ごとに reviewer verdict を判定して continuation を synthetic message で駆動する。
- plugin 内部からも `ctx.session.command({sessionID, name, text, ...})`（SessionApi.command）で同じ command を実行できる — Mace plugin の `mace_goal` tool がこの経路を使う。RPC `opencode.goal.get`/`changed` は read-only（set は command 経路のみ）。
- goal は system prompt の `<goal>` block（context hook が reminder を注入）と compaction summary に保持され、session 単位で分離（subagent/fork へは継承しない）。server 再起動で active goal は paused に落ちる（boot id による fencing）。

## 相関契約（提案）

native Goal（ハーネス所有の継続 loop）と Mace Marker（協調・所有権・検証の正本）は**別物として相関させる**。同一視も、片方を他方の代替にもしない。

- **正本の分担**: 目標の継続実行状態はハーネスの native goal が持ち、参加者・任期・delivery・evidence は Mace Marker が持つ。Mace は native goal の状態を**観測**し、Marker の bearer/session binding と相関させる。
- **入口**: ユーザーの Goal 一回投入で両方を確立するのが理想。実現可能性はハーネス別:
  - OpenCode: **verified**。`mace goal start` が binding の `session_namespace=opencode` + `session_ref` を使い `POST /api/session/{id}/command`（`opencode api` 経由）で native `/goal` を arm する。`mace_goal` tool は in-process の `ctx.session.command` を優先する。
  - Devin: ACP 保有 session では `session/prompt` "/goal <objective>" で native goal を正式に set できる（実測）。TUI session は排他 lock により外部 set 不可 — Mace が session を保有する形（ACP client として session を開く）か、Devin CLI 側の session 共有 API が必要。plugin hook が `/goal` 入力を観測できるかは未検証。
- **状態相関**: Marker status（active/transferring/closed）× native goal status（active/paused/completed/cleared/none）× session binding を対応付け、以下を検出する: native goal 未設定・停止・完了済みなのに Marker active、Marker closed なのに goal 継続、bearer 移譲後の旧 session の goal 残存（fencing: 旧 bearer の goal は pause/clear または session 終了で止める）。
- **失敗時**: native goal の paused/blocked/cleared を Marker の評価材料にし、未達を成功へ強制遷移しない。native goal が存在しないハーネス/接続不能は `unsupported`/`unverified` として capability matrix に明示する。

## 未検証・残件

- ~~Devin ACP `/goal` 経路~~ → verified（`session/prompt` で goal command 実行を実測）。残: TUI session への適用可否（lock により現状不可）、goal 状態の観測面（status prompt の応答形式）。
- Claude Code `/goal` の `-p`/Remote Control での観測面と、agent からの set 可否。
- Codex app-server の goal 状態公開面。
- ~~OpenCode goal plugin の RPC schema・command API~~ → verified（`POST /api/session/{id}/command` + `ctx.session.command`）。残: 実 session での arm→continuation→完了の live 証跡、`opencode.goal.get` RPC の plugin 内呼出形。
- 各ハーネスで「slash `/goal` 入力が plugin hook / prompt-submit に観測されるか」。
- goal 状態と Marker generation/bearer の fencing 規則の具体化（TD §15 との整合）。
