# M0〜M3 開発計画 — Mace

- Status: 骨格（設計確定待ち）
- 初期リリース: v0.1.0

> 本計画は Technical Design v1.0 Final と Concept v1.0 の確定後に詳細化する。
> 現時点ではマイルストーン境界と契約先行の原則のみを固定する。

## 原則

- 契約先行: CLI・型・設定スキーマ等の外部契約を先に確定し、実装は契約に従う。
- 各マイルストーンは GitHub Issue として durable に管理し、`release-0-1-0` ブランチへ ticket PR で統合する。
- 検証は `quality/profile.yaml` の stage 別ゲートに従う。

## マイルストーン

| Milestone | 内容 | 状態 |
| --- | --- | --- |
| M0 | プロジェクト初期化・基盤整備（M0-01: 本初期化） | 進行中 |
| M1 | 契約確定（CLI/型/スキーマ）とコア実装 | 未着手 |
| M2 | 周辺機能・統合・品質ゲート適用 | 未着手 |
| M3 | v0.1.0 リリース準備・publication | 未着手 |

## M0 タスク

- [x] M0-01: プロジェクト初期化（本ファイル群・toolchain・quality profile・Agent Skills・CI雛形）
- [ ] M0-02: 入力資料（Concept v1.0 / TD RC1 / 最終レビュー）の正本配置と TD v1.0 Final の確定
