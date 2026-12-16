# ADR-0002: 正本文書の配置と版管理

- Status: Accepted
- Date: 2026-11-29
- Context: M0-01 プロジェクト初期化。Concept / Technical Design / レビューの入力資料を正本として整備する必要がある。

## Decision

`docs/` を正本の配置場所とし、以下の構造・版管理ルールを採用する（詳細は `docs/README.md`）。

- `docs/CONCEPT-v1.0.md` — Concept v1.0。目的・要求の正本。**内容を変更しない**。変更は新版で行う。
- `docs/TECHNICAL-DESIGN-v1.0-rc1.md` — RC1 スナップショット。Final 確定後は凍結。
- `docs/TECHNICAL-DESIGN-v1.0.md` — Technical Design v1.0 Final。**確定後は技術設計の唯一の正本**。RC1 と最終レビューの 7 点を反映して作成する。
- `docs/FINAL-REVIEW.md` — 最終レビュー記録。指摘と Final への反映を追跡可能にする。
- `docs/DEVELOPMENT-PLAN.md` — M0〜M3 開発計画。契約先行の実装順序を定義。
- `docs/adr/` — 本ディレクトリ。長期的な判断の記録。

## 未確定事項

- 入力資料 3 点（Concept v1.0 / TD v1.0 RC1 / 最終レビュー）が未提供のため、Final の内容と 7 点の反映は保留。資料が推測で補完されないよう、各ファイルは「未提供」ステータスのスロットとして配置した。
- 実装契約（CLI・型・スキーマ）は Final 確定までコードへ落とさない（契約先行の原則により、契約なしの実装を開始しない）。

## M0-02 reconciliation

配置方針は維持。入力資料は対話からの内容転記として配置し、Technical Design Finalの単一正本化とレビュー7点の反映をADR-0003に記録した。上記未確定事項は歴史的な初期化時点の状態である。

## Guard catalog reconciliation（#402）

guard の naming/structure 規約（親子 token 重複・single-child directory）に適合させるため、正本 6 文書を `docs/` 直下へ平坦化した。`docs/concept/`・`docs/design/`・`docs/plan/`・`docs/reviews/`・`docs/research/` の各 directory は解消し、文書名・内容・役割は変更していない。`docs/adr/`・`docs/delivery/`・`docs/release/` の archive 構造は維持する。
