# Documentation map

| 正本・記録 | 役割 |
|---|---|
| [Concept v1.0](concept/CONCEPT-v1.0.md) | Frozen。目的・要求の上位正本 |
| [Technical Design v1.0 Final](design/TECHNICAL-DESIGN-v1.0.md) | 技術設計の唯一の正本 |
| [RC1 source record](design/TECHNICAL-DESIGN-v1.0-rc1.md) | 履歴資料（対話からの構造・差分転記、非正本） |
| [Final review](reviews/FINAL-REVIEW.md) | レビュー7点の内容転記・反映追跡 |
| [Development plan](plan/DEVELOPMENT-PLAN.md) | マイルストーン・実装順 |
| [Traceability](delivery/traceability.yaml) | 要求→Issue→検証・証跡 |
| [ADR](adr/) | 決定・変更理由 |

Concept変更は新しい版でのみ行う。Technical Design Finalを唯一の設計正本として保ち、必要な改訂を先に行う。Issue、PR、契約型、テストは正本を参照し、別の仕様を作らない。RC1とレビューは実装指示ではない。実機証跡が必要なGateは未検証のままであり、設計正本化はPASS判定を意味しない。会話の入力資料は正確な意味の保存を目的として統合・転記したもので、元の逐語ファイルを取得したものではない。

[Traceabilityの運用契約](delivery/README.md)を参照。Issue依存の正規metadataはOPS-01 (#43)でGitHub dependency metadataへ反映済み（ADR-0004）。検証入口はM0-02b (#44)のtracecheckで実装済み。
