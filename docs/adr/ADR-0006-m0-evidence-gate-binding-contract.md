# ADR-0006: M0 Evidence Gate の判定材料と Binding 契約の暫定対応 (M0-07 / #8)

Status: Proposed（#8 の human sign-off 待ち。実装/受入境界は ADR-0011）
Date: 2026-11-29
Related: ADR-0003, ADR-0011, Technical Design v1.0 Final §5.4/§5.5/§6/§27, Issue #8。

## 背景

M0 Evidence Gate（#8）は、Concept v1.0 の自走能力を実証するため、A-01〜A-14 probe と EG-01〜EG-05 を証跡付きで収束させ、Capability Matrix・Binding Contract Mapping・Native Integration Evidence・Supported Harness Manifest・ADR を確定することを要求する。判定は Agent 単独では行えず、明示的な human sign-off が必要である。

2026-11-29 時点で claude-code・codex・acp-claude-agent・opencode の4系統について probe を実施した。opencode は `serve` + HTTP API により Tailscale 越しの別ホスト（device-mac）で真の外部実行を verified で実証した（A-02 run-4）。

## 決定

### 1. 成果物の配置

M0-07 の判定材料は `experiments/native-binding/gate/` に集約する。

- `capability-matrix.yaml` — CapabilityEvidence 形式の確定 matrix
- `binding-contract-mapping.md` — §5 契約面→ネイティブ機構の対応
- `native-integration-evidence.md` — EG-01〜05 の証跡対応表
- `supported-harness-manifest.yaml` — 対象 harness の status/profile

### 2. 深い接続ペアの暫定選定

契約面の証跡が最も揃う **claude-code + opencode** を M0 の深いネイティブ協調ペアとして暫定選定する。claude-code は委譲・停止・権限・再開の中核面が verified、opencode は外部実行・切断耐性・排他が verified で補完的。acp-claude-agent は標準化境界として candidate、codex は quota により candidate（#5 収束待ち）。

> **更新（2026-11-30）**: #5 完了（PR #104、OpenRouter provider 経由）により codex は A-11 以外 verified で supported に昇格。claude-code↔opencode ペアの選定は XH-03〜07（v0.0.2 Native Delivery Loop 実機実証）で補強された。

### 3. conditional の扱い

TD §5.4「conditional は条件を機械判定できる場合のみ適格」に従い、全 conditional entry に機械判定可能な `condition` を明記した。特に：

- opencode A-10 は「隔離 profile（グローバル allow * 非含有）で deny が実効する」ことを条件とする。allow * 共存環境では権限制約として不適格。
- opencode A-04 は「foreground turn 限定で polling 完了判定可能」を条件とし、background job 含有 turn のハングは別途再現試験対象。
- claude-code A-02 は「claude.ai OAuth 環境での非対話外部実行受理」を条件とする。

> **更新（2026-11-30）**: claude-code A-02 は SSH-over-ACP（claude-agent-acp 0.113.0、run-4）経路で verified に到達。OAuth 直接経路のみ未検証の条件付き残件。

### 4. 未検証の扱い

codex の大半（A-02/03/06〜14）と acp の反復不足分は unverified/conditional のまま維持し、verified に格上げしない。#5（Codex quota 回復）完了を M0 全成立条件の前提とする。

> **更新（2026-11-30）**: #5 収束済み。codex は A-11（Advisory、app-server に schema 強制面なし）のみ unverified で他は verified。acp の反復不足分も #65 補完で解消。

## 帰結

- Binding 契約の対応関係が文書化され、M1 以降の製品 Binding 実装の入力となる。
- human sign-off により #8 が PASS 確定するまで製品 Binding（M1-08/M1-09）の正式サポート認定を保留する。候補Binding実装の着手可否と実装/受入依存の分離は ADR-0011 に従う。M1-01 以降の Domain/wire/Runtime 等の独立実装は #8 非依存で進める。
- codex 証跡の収束（#5）と acp の反復補完は #8 判定前の残課題。

> **更新（2026-12-01）**: 上記残課題は解消済み。XH-01〜14 と #216 `mace watch` / #251 watcher-owned `native_accepted` により、claude-code↔opencode を含む異種協調と binding 所有の wake/resume・配送状態報告が v0.0.2 製品コード上で実機完結（#98/#110 close）。残るのは human sign-off と Binding 契約の最終確定のみ。

> **更新（2026-12-02）**: #8 を能力成立・正式サポート認定の境界として扱う方針を ADR-0011 で固定した。M1-08/M1-09 の候補Binding実装は #8 sign-off を待たず、正式認定のみを #8 に紐付ける。
