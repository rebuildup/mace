# Native Integration Evidence (M0-07 / Issue #8)

Evidence Gate EG-01〜EG-05（TD §27）に対する証跡の対応表。EG-06〜09 は M0 対象外（OS常駐/SSH回復/Git異デバイス/実task価値）。

## EG 対応表

| EG | 内容 | 対応 capability | 証跡 | 状態 |
|---|---|---|---|---|
| EG-01 | 2ハーネス正式境界 | A-01, A-14 | claude-code/opencode/acp/codex の4系統で session・実行 ID・独立利用を実測 | 証跡あり（#8 判定待ち） |
| EG-02 | native→外部実行 | A-02 | opencode run-4: Windows→Tailscale→device-mac `opencode serve` でリモート推論完走（outcome=succeeded）。claude-code は conditional（OAuth 未取得） | opencode verified、claude-code conditional |
| EG-03 | 入力/待機/再開/停止 | A-04, A-06, A-07, A-08, A-09 | claude-code: resume/interrupt verified。opencode: session 継続・interrupt・境界 verified、待機は conditional（background job 完了は server API polling 前提）。acp: session/load・cancel・排他 verified（#65 補完） | 主要面は verified、待機の background job 面が conditional |
| EG-04 | Advisory 取得と隔離 | A-11 | claude-code: --json-schema で schema 適合 + --tools/--restricted で toolset 隔離（verified）。acp/opencode: prompt 制約 + client validation（conditional） | claude-code verified、他 conditional |
| EG-05 | 権限制約 | A-10 | claude-code verified、acp verified（set_mode/request_permission）、opencode verified（OPENCODE_CONFIG_CONTENT 包括 deny が global allow * に優先。部分 deny は shell 迂回のため包括 deny 前提） | 3 harness verified |

## 一次証跡の所在

- `../results/2026-11-29/<A-xx>/<harness>/run-<n>/` — ProbeResult JSON + transcript/log
- `../results/README.md` — 全 probe の集計表と実測サマリ
- `../environments/` — harness/OS/モデル/権限/認証方式の環境記録
- `capability-matrix.yaml` — CapabilityEvidence 形式の確定 matrix
- `binding-contract-mapping.md` — 契約面→ネイティブ機構の対応
- `supported-harness-manifest.yaml` — サポート対象 harness の確定 manifest

## 独立レビュー・禁止抜け道確認

- 全 probe は公開されたネイティブ操作面（CLI flag、公式 API、標準プロトコル ACP/JSON-RPC）のみを使用。システムプロンプト誘導・文字列横取り・内部ファイル改ざん・単なる CLI 起動による擬似合格は行っていない（TD §5.5 禁止例）。
- 未検証・部分的能力は verified として記録していない（result=conditional/unverified を維持）。
- Codex は quota 制約で大半 unverified。#5 完了が M0 全成立条件の前提。
