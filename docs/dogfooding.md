# Dogfooding 手順（v0.0.1）

Mace を実ハーネスのネイティブプラグインとして導入し、`mace authority serve`
（Mace Runtime）へ接続して協調状態を読み書きする手順。ACP/MCP 経由ではなく、
各ハーネス固有の plugin 仕様（ADR-0008）を使う。

## 前提

- `mace` CLI が PATH 上にある（`cargo install --path crates/mace-cli`、
  crates.io 公開後は `cargo install mace-cli`）
- 対象ハーネス CLI（`claude` / `codex` / `opencode`）が導入済み

## 1. Runtime 起動

```sh
mace authority serve --db .mace/authority.db --endpoint .mace/authority.json
```

endpoint ファイル（`{port, pid, protocol_version, host_version}`）が書き出され、
以降の `mace` コマンドと hook はこれを既定で読む。`MACE_ENDPOINT` で明示指定も可。

## 2. プラグイン導入

```sh
mace plugin pack --harness all --out /tmp/mace-plugins   # bundle 生成（検査用）
mace plugin install --harness claude-code   # claude plugin marketplace add + install
mace plugin install --harness codex         # codex plugin marketplace add + add
mace plugin install --harness opencode      # ~/.config/opencode/plugins/mace.ts 配置
mace plugin doctor                          # 各ハーネスの導入状態を検査
mace plugin list                            # 導入済み plugin の確認
mace plugin remove --harness <name>         # 解除（mace 管理ファイルのみ削除）
```

- claude-code / codex: `mace` CLI が embed した `.claude-plugin` marketplace
  bundle を各ハーネスのネイティブ plugin 機構で導入する。
- opencode: `@opencode/plugin` 製の `mace.ts`（`mace_status` tool + session
  context hook）を user plugins ディレクトリへ配置する。

## 3. hook の動作

| hook | 内容 |
| --- | --- |
| `SessionStart` | marker 集計（active/unowned/other）を `additionalContext` として注入 |
| `UserPromptSubmit` | プロンプトが協調関連語を含む場合のみ同様に注入 |
| `Stop` | ターン終了時に marker 集計を stderr へ報告 |

hook は `mace hook <name>` として実装され、authority 未到達時も exit 0 で
空出力を返す（fail-safe。ハーネスをブロックしない）。

## 4. 最小協調ループ（dogfooding）

plugin ロード済みのハーネスセッション内で、エージェントは自分の shell/Bash
tool から `mace` CLI を実行できる。これが v0.0.1 の「書き込み」経路である
（plugin hook 自体は読み取り専用の context 注入）。

```sh
mace marker create --policy <policy> --anchor '<json>'   # marker 作成
mace marker list                                          # 一覧
mace participant register <file.json>                     # participant 登録
mace delivery submit ...                                  # mailbox 配送
```

## 5. 検証済み証跡（2026-11-29, Windows）

- claude-code: `claude plugin list` に `mace@mace`。`--debug` ログで
  SessionStart/UserPromptSubmit/Stop の3 hook が status 0、
  `additionalContext` に実 authority の marker 集計が注入されたことを確認。
  セッション内エージェントが Bash tool 経由で `mace marker list`（→ 1件）と
  `mace marker create`（→ 新規 id 発行、authority 側で永続化）を実行。
- codex: `codex plugin marketplace add` + `plugin add` 成功。
  `codex exec` で `hook: SessionStart` / `Completed` を確認
  （モデル quota 切れのため turn 自体は未検証）。
- opencode: `~/.config/opencode/plugins/mace.ts` 配置後、opencode ログで
  plugin ロード成功（エラーなし）。`tools.mace_status()` がエージェントから
  呼び出されることを確認（tool 登録済み）。

## 6. 既知の制約

- hook は context 注入のみ。marker 取得・転送などの協調操作は CLI 経由。
- opencode plugin の `mace_status` は読み取り専用。
- codex hook の context 注入形式は install 時の互換フィールドに依存
  （未対応フィールドはハーネス側で無視される）。
- authority は loopback TCP のみ。リモートハーネスからの直接接続は v0.0.1 範囲外。
