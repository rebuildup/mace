# Traceability

`traceability.yaml` は JSON-compatible YAML 1.2 として管理する。初期設計commitに対応する要求、契約、検証ID、GitHub Issueと依存関係の投影である。Issue本文の受入条件や技術設計を上書きしない。

- `work_units`: 作業単位→Issue番号、担当範囲、依存、計画状態。
- `coverage`: FR/NFR/INV/F/AC/A/EG→担当work unit/Issue→検証ID→status/evidence。
- `NOT RUN` は未実施。PASSには対象SHA、実行環境・手順・期待/実測・証跡を要求する。
- Planning modeでは欠損・未知ID・参照先欠落・循環・未割当を拒否する。Qualification modeは必須NOT RUN/FAIL/BLOCKED・根拠なしPASS・候補と異なるSHAを拒否する。
- 初期の機械検証とCI入口は #44、RCでの収束は #35。現時点はGitHub API readbackに対する計画整合チェックのみ実施済みであり、validatorの実装・製品テストは未実施。
- GitHubネイティブIssue依存metadataは #43 で設定・readbackする。現在は本文の具体的blocked-byと本ファイルの対応を確認済み。
