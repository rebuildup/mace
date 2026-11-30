# ADR-0008: ハーネス別ネイティブプラグイン統合

- Status: Accepted（v0.0.1 provisional）
- Date: 2026-11-29
- Issues: #84（設計）、#85（packaging）、#86（dogfooding）、前提調査 #83
- 関連: ADR-0006（binding contract）、ADR-0007（v0.0.1 scope）

## Context

Mace を crates.io から導入できる Runtime/CLI としてだけでなく、各エージェントハーネスの正式なプラグインとしても導入・利用・更新できる構成が求められた。ACP/MCP への統一は目的とせず、ハーネス固有の拡張点を直接利用する（ユーザー指示）。調査結果は `docs/research/harness-plugin-surfaces.md`。

## Decision

### 1. プラグイン単位はハーネスネイティブ形式

ハーネスごとに公式の plugin 形式で成果物を生成する。Mace 共通のメタ情報は `plugin.json` の description/metadata に写し、変換は `mace plugin pack` が担う。

| ハーネス | 成果物 | 結合方式 |
|---|---|---|
| claude-code | `.claude-plugin/plugin.json` + `hooks/hooks.json` + `hooks/*.sh` | lifecycle hooks（SessionStart/UserPromptSubmit/Stop）から `mace` CLI を呼び、authority endpoint の状態を読み書き |
| codex | `.codex-plugin/plugin.json` + `hooks/hooks.json`（同一 script 共有可） | 同上。marketplace は `.claude-plugin/marketplace.json` 互換 path も読むため共用 repo で配布可能 |
| opencode | `Plugin.define` の TS/JS package（`.opencode/plugins/mace.ts` or npm） | in-process で authority endpoint に直接 JSON-RPC（socket）+ custom tool 公開 |
| acp agents | 対象外 | binding（#72）が既に担う。plugin 面の追加拡張点なし |

### 2. Runtime 接続契約

- Endpoint discovery: `$MACE_STATE_DIR/authority.json` → `./.mace/authority.json`（#73 の `net::default_endpoint_path` と同一規則）
- Transport: 127.0.0.1 TCP + JSONL JSON-RPC（`mace-protocol`）。plugin は `mace` CLI subprocess 経由でも直接 socket でもよい。**hook 型 plugin（claude/codex）は短命 process のため CLI subprocess が実用解**。opencode plugin は直接 socket。
- 「CLI 呼出」は plugin の内部実装手段であり、統合の完成形は「ハーネス公式 plugin 機構によるロード・lifecycle hook・状態読書き」。MCP サーバー登録のみ・手動 CLI のみは完成とみなさない（Issue #86 受入条件）。

### 3. CLI 契約（`mace plugin`、#85 で実装）

- `mace plugin pack --harness <name> --out <dir>`: 成果物生成
- `mace plugin install --harness <name> [--source <dir|git>]`: 検出→配置→検証
- `mace plugin list/remove/doctor`: 状態確認・自前管理ファイルのみ除去
- install は harness 既存設定を壊さない（merge ではなく mace 管理 namespace に配置）

### 4. Capability 写像

plugin が観測した harness 能力は `mace-core::CapabilityProfile` の capability key に写像する。plugin manifest の `x-mace-capabilities` で宣言し、verified/conditional/unsupported/unverified を M0 証跡（capability-matrix.yaml）と照合。未検証を verified にしない。

### 5. 互換性管理

- 各 plugin manifest に `x-mace-runtime-version`（semver 範囲）と `x-harness-version-tested` を記録
- `mace doctor` が harness version を検出し非対応を警告
- codex hooks は non-managed → 初回 trust が必須（dogfooding 手順に明記）

## Consequences

- claude-code/codex は hook command 型のため `mace` binary が PATH に必要 → crates.io install が前提条件になる（v0.0.1 の目的と整合）
- opencode plugin は npm/bun 実行環境が前提。配布は local dir で開始し、npm 公開は v0.1.0 以降
- marketplace repo は `.claude-plugin/marketplace.json` 1 本で claude-code + codex をカバー可能（検証要）
- plugin から authority への書き込みは admin.* provisional surface を使う。M1-06 の正式 contract 確定時に移行

## Non-goals（v0.0.1）

- gemini-cli 等その他ハーネス
- 公開 marketplace/npm registry への登録（ローカル・git 配布まで）
- plugin 経由の transfer 操作 UI（v0.1.0 M1-11/12）
