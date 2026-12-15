# XH-04: 異種ハーネス間ネイティブ協調 + term 境界所有権移動 実証（#98 Stage-1 / #110）

2026-11-30 実施。release-0-0-2 系の delivery loop + marker lifecycle wire
（#123/#125/#126/#128/#129/#130）に対し、claude-code 系 originator と opencode 系
worker が Mace authority のみを介して ownership 取得 → 委譲 → native wait →
結果返却（consumed）→ term 境界での所有権移動 → generation fencing までを
完結した記録。XH-03 の delivery loop に marker ライフサイクルを加えた発展形。

## 構成

- authority: `mace authority serve`（loopback、`/tmp/mace-xh04b/.mace/authority.json`、port 64960）
- marker: `a75f5c48-439f-4ee7-b6bd-3b7b7cfe6fa9`
- participant A（originator/bearer）: `aaaaaaaa-0000-4000-8000-0000000000a1`（claude-code 2.1.332, openrouter-free / nvidia/nemotron-3-ultra-550b-a55b:free）
- participant B（worker）: `bbbbbbbb-0000-4000-8000-0000000000b2`（opencode 2.4.2, 同モデル）
- bearer executions: A=`11111111-…e1` → B=`22222222-…e2`（transfer で交代）

## フローと証跡

1. **ownership 取得 + 委譲（claude-code, native Bash）**: `originator.sh` を
   エージェントが実行（`originator.log`）。`mace marker event
   ownership_acquired` で marker が unowned→active（bearer=EXEA, gen=1）、
   `mace delivery send --from <PA>` で delivery
   `a50c6b57-4690-4584-95df-ad29e1e1055e`（`payload_ref=task:compute-fib10-xh04`、
   `originator=PA` 帰属記録済み）を submit → host_accepted。
2. **native wait + 結果返却（opencode, plugin tools）**: `worker.log` —
   `mace_await` が delivery を捕捉し `native_accepted` を自動報告
   （HostAccepted→Delivered）、`mace_complete` で
   `result_ref=reply:task:compute-fib10-xh04=55` を記録 → consumed。
   遷移は `transition-log.json` に全行記録（audit fix #127 が有効）。
3. **term 境界 transfer + activation（operator CLI 駆動）**:
   `transfer-session.log` — reevaluation_required→transfer_selected→
   `admin.marker.commit`（gen 1→2, bearer EXEA→EXEB）→activation_confirmed。
   marker は active/gen2/new term（`marker-final.json`）。
   ガバナンス判断自体は M1+ scope のため operator が wire を駆動した点は
   Stage-1 の成立性実証として正直に記録する。
4. **generation fencing（INV-03）**: transfer 後の `expected_generation=1`
   submit は `StaleGeneration` で拒否、gen=2 の新規 send は受理
   （`transfer-session.log` 末尾）。

## 判定

- **成立**: 2 つの独立ハーネスが Mace の共有状態のみを介して、ownership 取得 →
  委譲 → native wait → 結果返却 → term 境界での所有権移動 → fencing を完結。
  #98 Stage-1 の「marker acquire → mailbox 配送 → 相手 session 実行 →
  term 境界 transfer → activation の一連」の marker/mailbox 側が一次証跡で確認。
- **使用した Mace surface**: admin.marker.event/commit（#129/#130 で新設）、
  delivery submit/send/await/get/complete、admin.participant.register、
  hook/plugin notify（claude は hook context、opencode は session notify）。
- **未対応/制約（conditional）**:
  - transfer の**判断**（誰が・いつ TransferSelected するか）は operator/CLI
    手動。advisory/governance 駆動は M1-10/M1-11 scope であり本実証の範囲外。
  - bearer execution は実 executions テーブル行を持たない UUID（v0.0.x の
    delivery.execution_id 同様、実行実体の登録は M1+ scope）。
  - session resume の実機検証（`admin.session.bind/get` の e2e 利用）は未実施。
  - opencode worker は free モデルのため tool 呼出しに複数試行を要した
    （`worker.log` に試行過程を保存）。

## 参照

- Issue: #98（Stage-1）、#110（Stage-2/製品統合）、#8 Evidence Gate
- 実装: #118, #123, #125, #126, #128, #129, #130
- 前段実証: `../2026-11-29/XH-01/`、`../2026-11-29/XH-02/`、`../2026-11-30/XH-03/`
- 設計: `docs/adr/ADR-0009-native-delivery-loop.md`、TD §8.2/§15（marker/transfer）
