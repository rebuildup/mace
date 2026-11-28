# Documentation map

Mace の正本（source of truth）の配置と版管理ルール。

## 正本一覧

| 文書 | 役割 | 状態 |
| --- | --- | --- |
| `concept/CONCEPT-v1.0.md` | プロダクトの目的・要求。**要求の正本。変更しない** | 入力資料未提供・配置待ち |
| `design/TECHNICAL-DESIGN-v1.0.md` | 技術設計の正本（Technical Design v1.0 Final）。RC1 と最終レビューの指摘を反映した版 | 入力資料未提供・配置待ち |
| `design/TECHNICAL-DESIGN-v1.0-rc1.md` | Final の入力となった RC1 スナップショット | 入力資料未提供・配置待ち |
| `reviews/FINAL-REVIEW.md` | Technical Design v1.0 RC1 に対する最終レビュー（7点の指摘を含む） | 入力資料未提供・配置待ち |
| `plan/DEVELOPMENT-PLAN.md` | M0〜M3 の開発計画。契約先行の実装順序を定義 | 骨格のみ・内容は設計確定後 |
| `adr/` | 長期的な設計・運用判断の記録 | ADR-0001, ADR-0002 あり |

## 版管理ルール

- Concept v1.0 は確定版として扱い、内容を変更しない。変更が必要な場合は新しい版（v1.1 等）として起こし、旧版を残す。
- Technical Design は `RCn`（レビュー候補）→ `Final`（正本）の順で版を重ねる。Final 確定後に RC 版を編集しない。
- レビュー記録は `reviews/` に残し、指摘と Final への反映対応を追跡可能にする。
- 実装の契約（型・CLI・設定スキーマ等）は Technical Design Final を正本とし、コードはそれに従う。乖離が生じた場合は設計側を先に更新する。
