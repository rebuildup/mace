# Live Binding Contract Test — 2026-12-04（#8 sign-off 判定材料）

release-0-1-0 系統で候補 Binding の live contract test（`crates/mace-bindings/tests/*_live.rs`）を実機再実行した記録。M0 probe 証跡（2026-11-29〜12-01）とは別に、**製品 Binding 実装が現在のコードで実ハーネスと契約経路を完走する**ことの current-SHA evidence。

## 対象コード

- 実行 branch: `22-local-autonomy-evaluation` @ `e2d5d58`
- `crates/mace-bindings` / `mace-core` / `mace-protocol` / `mace-runtime` / `mace-cli` は `origin/release-0-1-0` @ `37bc4cc`（PR #309 merge）と diff 0 であることを確認済み。差分は `crates/mace-dev`（loadcheck/execseed、評価基盤）と `experiments/` のみ。
- したがって本記録は release-0-1-0 head の Binding コードに対する実測として扱える。

## 結果

| test | harness | 結果 | wall | 備考 |
|---|---|---|---|---|
| `opencode_live_contract` | opencode 2.4.4 (serve HTTP API) | **PASS** | 13.78s | `MACE_OPENCODE_LIVE=1`、model `minimax/MiniMax-M3.1-Flash`。session create → prompt turn `succeeded` → interrupt 受理 → `OpenCodeBinding` profile honesty まで完走 |
| `claude_code_live_contract` | claude-code 2.1.335 (stream-json) | **PASS** | 30.70s | `MACE_CLAUDE_CMD=bun C:\Users\rebui\.dotfiles\script\agent.ts claude-minimax`（dotfiles agent launcher 経由、MiniMax-M3.1-Flash）。spawn → user prompt → `system/init` session id → `result` → `--resume` 継続 → interrupt 受理まで完走 |

実行コマンド（抜粋）:

```sh
MACE_OPENCODE_LIVE=1 MACE_OPENCODE_MODEL=minimax/MiniMax-M3.1-Flash \
  cargo test -p mace-bindings --test opencode_live -- --nocapture

MACE_CLAUDE_CMD='bun C:\Users\rebui\.dotfiles\script\agent.ts claude-minimax' \
  cargo test -p mace-bindings --test claude_code_live -- --nocapture
```

## カバーした契約面

- **opencode**: `opencode serve` spawn → session.create（`ses_*`）→ run_turn outcome=succeeded → interrupt API → session info → binding_kind/session_namespace の profile honesty。
- **claude-code**: stream-json spawn → `system/init` の session_id 捕捉 → `result` turn → 新プロセス `--resume <session_id>` での session 継続（A-06/A-12 面）→ `interrupt` control_request 受理（A-08/A-09 面）。

## 未実施・既知の注意

- `acp_live_contract` は **NOT RUN**: `claude-agent-acp` が内部で spawn する `claude` は claude.ai OAuth が期限切れであり、dotfiles の provider 注入（`agent.ts` route）は `claude.*` harness 専用で ACP agent への env 注入経路が未整備。M0 probe 証跡（`../2026-11-29/A-*/acp-claude-agent/`、OpenRouter env auth）は有効のまま。provisional ACP binding の正式認定は #8 の対象。
- claude-code の初回実行は cold start（bun wrapper + claude 起動）で stream-json の最初の message まで 5 秒を超え、binding の read-gap timeout（`recv` 5s）により `Timeout("read")` で 1 回失敗。再実行で PASS。この false-negative は Issue #311 で修正済み（gap timeout を poll interval 化し turn deadline に委譲）。修正後の再実行でも PASS（44.65s）。
- codex の live contract test は存在しない（codex は候補 Binding 対象外）。
- これらは live contract の局所検証（T2/T4 相当）であり、A-01〜14 / EG-01〜05 の認定判定を代替しない。
