# XH-01: 異種ハーネス間ネイティブ協調 Stage-1 成立性実証（#98）

2026-11-29 実施。Mace authority（v0.0.1 + delivery.list, #100）に対し、
claude-code 系と opencode 系の独立ハーネスが marker/mailbox(delivery) のみを
介してタスク委譲→受領→応答を完結した記録。

## 構成

- authority: `mace authority serve`（loopback、/tmp/mace-xh/.mace/authority.json）
- marker: `01ccf981-938f-4823-8691-1d2067ab1070`（generation 0）
- participant A: `aaaaaaaa-0000-4000-8000-0000000000c1`（claude-code, agent router openrouter-free）
- participant B: `bbbbbbbb-0000-4000-8000-0000000000b2`（opencode 2.4.2, seaglass-alpha-free）

## フローと証跡

1. **claude-code → Mace**: `claude-submit.log` — エージェントが `mace marker list` /
   `mace delivery submit d1.json`（A→B, payload_ref=`task:compute-fib10`）/
   `mace delivery list --participant <B>` を Bash/Write tool で実行。delivery
   `d1111111-…` state=pending を確認。
2. **opencode → Mace（受信発見）**: `opencode-reply.log` — `mace delivery list
   --participant <B>` で task delivery を発見（#100 の delivery.list が受信側
   discovery を成立させた）。fib(10)=55 を計算。
   なお agent は delivery_id の UUID 不正（`r` 始まり）を検出し最小修正して再 submit
   — 実運用での validation フィードバックとしても有意。
3. **opencode → Mace（応答）**: `delivery-reply.json` — B→A へ
   `mode=native_reply`, `payload_ref=reply:fib10=55` の delivery
   `11111111-…` を submit。
4. **claude-code → Mace（受領確認）**: `mace delivery list --participant <A>` で
   `reply:fib10=55` を取得（最終 CLI 照合済み、両 delivery が authority に永続化）。

## 判定

- **成立**: 2 つの独立ハーネスが Mace の共有状態のみを介して委譲→受領→応答を完結。
  ACP/MCP への統一なし。各ハーネスは自身のネイティブ tool（claude: Bash/Write、
  opencode: shell/execute + mace_status plugin tool）を使用。
- **使用した Mace surface**: marker list/create、participant register、
  delivery submit/list/inspect、plugin hook（SessionStart context 注入は
  claude -p 実行時にも発火確認済み・#86）。
- **未対応/制約**: delivery state は pending のまま（host/binding による
  Dispatch→Consumed 遷移は v0.0.1 では未接続。loopdemo の in-process 経路のみ）。
  payload_ref は参照のみで payload 本文の CAS 格納は未実装。Stage-2（#8 判定後）
  で製品 Binding として実装する範囲。
