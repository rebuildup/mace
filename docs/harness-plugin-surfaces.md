# Harness Plugin Surfaces — 調査記録（#83）

調査日: 2026-11-29。一次ソース: 各ベンダー公式 docs / CLI 実機。ハーネス固有の拡張点を直接利用する方針（ADR-0008 の前提）。ACP/MCP への統一は目的としない。

## claude-code

- **Plugin**: `.claude-plugin/plugin.json`（name 必須、version/description/hooks 等）。marketplace は `.claude-plugin/marketplace.json`（name/owner/plugins[]、source は path or git）。`claude plugin marketplace add` / `/plugin` UI で導入。
- **Hooks**: `hooks/hooks.json`（settings と同形）。イベント: SessionStart/SessionEnd（per session）、UserPromptSubmit/Stop/StopFailure（per turn）、PreToolUse/PostToolUse/PostToolUseFailure/PostToolBatch/PermissionRequest/PermissionDenied（per tool call）、PreCompact/PostCompact、SubagentStart/Stop、Notification 等。command hook は stdin に JSON context、decision control（allow/deny/ask）で block 可能。timeout 既定あり（PreToolUse 600s 等）。
- **Skills/commands**: `skills/` `commands/` を plugin root に置ける。
- **MCP**: settings の mcpServers（標準的な接続面。Mace の主経路にはしない）。
- **示唆**: hook command → `mace` CLI 呼出が sanctioned な lifecycle 統合。SessionStart で `mace participant register` 相当、UserPromptSubmit で marker 文脈注入、Stop で状態報告が可能。

## opencode

- **Plugin**: npm package or ローカル dir。`Plugin.define({id, setup(ctx)})`（`@opencode/plugin`）。server part（tools/hooks/integrations/commands/agents 追加）、TUI part、GUI part、RPC part の組合せ。`.opencode/plugins/*.ts|js` は自動 load、`opencode.json` の `plugins` で package/dir 指定 + options。
- **Context**: `ctx` は OpenCode server client 相当 + plugin-only methods（transform/hook/reload/registration）。`ctx.location`（directory/project）、`ctx.storage`（plugin id scope）、`ctx.options`。
- **Load/update**: package は npm or local dir。update は package version 更新 + reload。uninstall は config から除去。
- **示唆**: JS/TS で in-process 動作 → `net` socket で authority endpoint に直接 JSON-RPC 可能（CLI subprocess 不要の深い統合）。custom tool 追加で `mace_*` tool をエージェントに公開可能。

## codex

- **Plugin**: `.codex-plugin/plugin.json`（後方互換）または agent-plugins.org schema 1.0.0 の `plugin.json`（`extensions.com.openai.hooks` で hook path 指定）。bundled MCP servers と lifecycle hooks を同梱可。
- **Hooks**: `hooks/hooks.json`（既定 discovery）または config `[hooks]` / `$CODEX_HOME/hooks.json` / `.codex/hooks.json`（trusted project）/ system paths。イベント: SessionStart/SessionEnd/SubagentStart/SubagentStop、UserPromptSubmit、PreToolUse/PostToolUse、PermissionRequest、PreCompact/PostCompact、PreModelRequest/PostModelRequest、Interrupt、Stop。
- **Marketplace**: `.agents/plugins/marketplace.json`（新）/ `.claude-plugin/marketplace.json`（互換）/ `.cursor-plugin/marketplace.json` を repo root に置く。`codex plugin marketplace add owner/repo` → `codex plugin add name@market` → `codex plugin remove`。`/plugins` ブラウザあり。`--json` 出力対応。
- **Hooks の信頼**: plugin-bundled hooks は non-managed → ユーザー review/trust まで skip。public plugin directory 対象外（hooks 含有時）。
- **示唆**: Claude Code と hooks.json 形状が酷似 → hook script を共有可能。marketplace.json も `.claude-plugin/` 互換 path を読むため、1 repo で両ハーネスに配布可能。

## ACP 系 agent（claude-agent-acp 等）

- ACP 自体が session/prompt/cancel の binding 面（#72 で実装済み）。プラグイン面の追加拡張点は ACP 仕様上は clientCapabilities/fs/terminal/MCP 程度で、ハーネス側 plugin 機構ではない。Mace 側からは binding として扱い、plugin 統合の対象外とするのが自然。

## 配布・更新・解除の共通構造

| ハーネス | 配布単位 | install | update | remove |
|---|---|---|---|---|
| claude-code | plugin dir / marketplace repo | `claude plugin install` or `/plugin` | version field + reinstall | `/plugin` uninstall |
| opencode | npm package / local dir | `plugins` config or `.opencode/plugins/` | package version + reload | config/dir 除去 |
| codex | plugin dir / marketplace repo | `codex plugin add` | marketplace snapshot refresh | `codex plugin remove` |

## 未対応・要確認

- claude-code hooks の HTTP hook 型（command 以外）— v0.0.1 は command hook のみ想定
- opencode plugin の server での長寿命接続管理（reconnect/endpoint 変更時の挙動）— 実装時に検証
- codex plugin の hooks trust フロー（初回ユーザー承認が必須）— dogfooding 手順に含める
- gemini-cli 等その他ハーネス — v0.0.1 対象外（必要になった時点で追加調査）
