# Native Integration Evidence (M0-07 / Issue #8)

Evidence Gate EG-01〜EG-05（TD §27）に対する証跡の対応表。EG-06〜09 は M0 対象外（OS常駐/SSH回復/Git異デバイス/実task価値）。

## EG 対応表

| EG | 内容 | 対応 capability | 証跡 | 状態 |
|---|---|---|---|---|
| EG-01 | 2ハーネス正式境界 | A-01, A-14 | claude-code/opencode/acp/codex の4系統で session・実行 ID・独立利用を実測 | 証跡あり（#8 判定待ち） |
| EG-02 | native→外部実行 | A-02 | opencode run-4: Windows→Tailscale→device-mac `opencode serve` でリモート推論完走（outcome=succeeded）。claude-code/acp-claude-agent/codex も SSH-over-ACP / ssh stdio 経由で verified（claude.ai OAuth 直接経路は未検証） | verified（OAuth 直接経路を除く） |
| EG-03 | 入力/待機/再開/停止 | A-04, A-06, A-07, A-08, A-09 | claude-code: resume/interrupt verified。opencode: session 継続・interrupt・境界 verified、待機は conditional（background job 完了は server API polling 前提）。acp: session/load・cancel・排他 verified（#65 補完） | 主要面は verified、待機の background job 面が conditional |
| EG-04 | Advisory 取得と隔離 | A-11 | claude-code: --json-schema で schema 適合 + --tools/--restricted で toolset 隔離（verified）。acp/opencode: prompt 制約 + client validation（conditional）。codex: unverified（app-server に schema 強制面なし） | claude-code verified、acp/opencode conditional、codex unverified |
| EG-05 | 権限制約 | A-10 | claude-code verified、codex verified（approval=never+readOnly fail-closed）、acp verified（set_mode/request_permission）、opencode verified（OPENCODE_CONFIG_CONTENT 包括 deny が global allow * に優先。部分 deny は shell 迂回のため包括 deny 前提） | 4 harness verified |

## 一次証跡の所在

- `../results/2026-11-29/<A-xx>/<harness>/run-<n>/` — ProbeResult JSON + transcript/log
- `../results/README.md` — 全 probe の集計表と実測サマリ
- `../environments/` — harness/OS/モデル/権限/認証方式の環境記録
- `capability-matrix.yaml` — CapabilityEvidence 形式の確定 matrix
- `binding-contract-mapping.md` — 契約面→ネイティブ機構の対応
- `supported-harness-manifest.yaml` — サポート対象 harness の確定 manifest

## 異種ハーネス協調の実機実証（XH-01〜07）

capability probe とは別に、Mace 自身の delivery loop を介した claude-code ↔ opencode の異種協調を実施した。

| run | 日付 | 内容 | 証跡 |
|---|---|---|---|
| XH-01 | 2026-11-29 | CLI 自発的操作による協調 | `../results/2026-11-29/XH-01/` |
| XH-02 | 2026-11-29 | plugin tool による native wait | `../results/2026-11-29/XH-02/` |
| XH-03 | 2026-11-30 | 異種ハーネス native delivery loop（host/binding 自動 driver） | `../results/2026-11-30/XH-03/` |
| XH-04 | 2026-11-30 | native loop + term 境界の所有権移動（#98 Stage-1） | `../results/2026-11-30/XH-04/` |
| XH-05 | 2026-11-30 | native session resume 連携 | `../results/2026-11-30/XH-05/` |
| XH-06 | 2026-11-30 | Git ObjectiveAnchor 保持の実タスク異種協調 | `../results/2026-11-30/XH-06/` |
| XH-07 | 2026-11-30 | submit→wait→notify→reply→resume 単一 run 統合（#110 受入） | `../results/2026-11-30/XH-07/` |
| XH-08 | 2026-11-30 | 非誘導ネイティブ協調ループ再検証（コマンド列・ツール名なしプロンプト） | `../results/2026-11-30/XH-08/` |
| XH-09 | 2026-11-30 | plugin-native submit を含む非誘導協調ループ（#156 `mace_send`） | `../results/2026-11-30/XH-09/` |
| XH-10 | 2026-11-30 | native_reply 相関返却の非誘導検証 | `../results/2026-11-30/XH-10/` |
| XH-11 | 2026-12-01 | 異種ハーネス × 非誘導協調（codex PA / opencode PB、CLI 経路） | `../results/2026-12-01/XH-11/` |
| XH-12 | 2026-12-01 | 異種ハーネス × 非誘導 × 両側 native tool のみ（codex MCP ↔ opencode plugin） | `../results/2026-12-01/XH-12/` |
| XH-13 | 2026-12-01 | resume 後の非誘導 inbox 照合（transport は CLI fallback、endpoint stale が原因） | `../results/2026-12-01/XH-13/` |
| XH-14 | 2026-12-01 | resume leg の MCP-native 再検証（endpoint failover #175 適用、stale copy 条件で再現） | `../results/2026-12-01/XH-14/` |

判定は各 README を参照。receiver 側 `reply_to` 自動照合・execution-scoped membership（M1+）等の残存制約は conditional/known limitation として記録済み。

## binding 所有の wake/resume 自動化（#216/#251）

capability probe とは別に、delivery loop の外部イベント起点 wake/resume を `mace watch` で実装・実機検証した。binding 側 watcher が `delivery.await` を保持し、delivery 到着を検出すると `--wake-command`（harness resume/notify の deployment 宣言）を dispatch する。受理した wake dispatch に対しては watcher 自身が `native_accepted` を報告するため（#251 / PR #252）、resumed session が accept を報告するために Mace CLI を選ぶ必要はない。`consumed` への遷移は resumed session / plugin の binding 報告（`delivery.complete` / `mace_complete`）に委ね、operator 手動 CLI を正常経路の前提としない。auto-bind → 実 opencode session resume → `consumed` まで自律完結した smoke は `docs/dogfooding.md` と Issue #110 の記録を参照。

## 製品側候補 Binding の実装証跡（release-0-1-0、2026-12-04 追記）

ADR-0011 に従い、#8 sign-off を待たずに実装依存（#9/#10/#15）の成立後に着手された候補 Binding が release-0-1-0 に land している。これらは **候補実装の証跡であり、正式サポート認定・verified 能力の宣言ではない**。capability matrix / manifest の verified/conditional/unverified 評価は M0 probe 証跡（2026-11-29〜12-01）に基づくまま変更しない。

| 候補 | Issue | PR | merge commit | 内容 |
|---|---|---|---|---|
| Native Binding A（claude-code） | #16 (M1-08) | #279 | `3c94215` | stream-json プロトコル経由の正式接続。`crates/mace-bindings/src/claude_code.rs` + live contract test（`tests/claude_code_live.rs`、`MACE_CLAUDE_CMD` 設定時のみ実行） |
| Native Binding B（opencode） | #17 (M1-09) | #280 | `89a48e8` | `opencode serve` HTTP API + `ServerAttach` 経由の正式接続。`crates/mace-bindings/src/opencode.rs` + live contract test（`tests/opencode_live.rs`） |
| Advisory runner（claude-code） | #18 (M1-10) | #284 | `dc87b75` | read-only 強制隔離付き advisory runner（A-11 面の製品側実装） |
| Advisory runner（opencode） | #18 (M1-10) | #287 | `37fc30c` | deny-all read-only 隔離付き advisory runner |

- これらの PR は ticket-class として CI（fmt/clippy/test/lint）通過後に自律 landing されており、各々の局所検証証跡は PR 本文に記録されている。
- #8 の受入条件（A-02/03/04/06/08/10 必須、ログ再読・独立レビュー・禁止抜け道確認、2 独立ハーネスの深いネイティブ接続証明）は本節の追加によって変更しない。候補 Binding の存在は「Binding 契約を実装・試験する土台ができた」ことの証跡であり、能力認定そのものではない。
- M1-10 の残りスライス（advisory.request dispatch、`admin.marker.advise` wire surface、outcome の marker event commit）は PR #282/#283/#285/#286/#288 で land 済み。#18 の issue は #16/#17 の受入（#8 待ち）と併せて open のまま。
- 2026-12-04: 両候補 Binding の live contract test を現行コードで再実行し、opencode / claude-code ともに PASS を確認（`../results/2026-12-04/LIVE-CONTRACT-TESTS.md`）。acp live test は認証注入経路未整備のため NOT RUN（M0 probe 証跡は有効）。claude-code cold start での 5s read-gap timeout 1 件を既知の制約として記録。

## 証跡対象 SHA

- v0.0.2 RC freeze: `ab39097`（release-0-0-2 の最終コード head、PR #243 merge commit。Release PR #141 head `23afd0b` は freeze 以降が docs-only の evidence 追記のみ）
- 旧 freeze pin `5252049` / PR #141 head `a4b5d2f` はその後の統合で `ab39097` へ更新済み。コード freeze の正本は release-0-0-2 の `docs/release/v0.0.2-verification.md`
- release-0-1-0 系統の候補 Binding 層: 上表の merge commit（2026-12-02 時点）。本 gate 文書の 2026-12-04 更新時点の release-0-1-0 head は `37bc4cc`（PR #309 merge）
- 本 gate 文書の更新: release-0-1-0 系統（#8 branch）

## 独立レビュー・禁止抜け道確認

- 全 probe は公開されたネイティブ操作面（CLI flag、公式 API、標準プロトコル ACP/JSON-RPC、ハーネス公式 plugin 機構）のみを使用。システムプロンプト誘導・文字列横取り・内部ファイル改ざん・単なる CLI 起動による擬似合格は行っていない（TD §5.5 禁止例）。
- 未検証・部分的能力は verified として記録していない（result=conditional/unverified を維持）。
- Codex は #5 で OpenRouter provider（CODEX_HOME=/tmp/codex-or-home, wire_api=responses）経由の A-probe を完走し、A-01〜14 のうち A-11 以外を verified（PR #104）。ChatGPT subscription quota には依存しない検証経路であり、quota 制約はもはや未検証の理由ではない。
