# Mace 開発計画

Concept v1.0 / Technical Design v1.0 Finalを参照する。v0.0.1 基盤リリース（`release-0-0-1`、ADR-0007）を v0.1.0 に先行させ、M0 の未確定事項に依存しない Core・wire 契約・SQLite・管理 CLI・provisional ACP binding を crates.io 公開可能な状態で提供する。v0.1.0 の製品成立条件（M0〜M3、AC-01〜15）は変更しない。M0-01完了（d3bf32e、Windows setup/test/lint/buildは初期化報告）。M0-02は正本とIssue/traceabilityの整備。RC1のM0-02 fixtureはM0-02aとして分離し、それ以外のIDを変更しない。全M0〜M3をrelease-0-1-0に統合する。

| Gate | Scope | Exit |
|---|---|---|
| M0 | fixture, Claude/Codex/ACP, Advisory, Capability Matrix | A-01〜14/EG-01〜05。重要Probeが未成立ならBLOCKED。M0-07の明示Sign-off |
| M1 | local multi-scope, domain/wire, SQLite/ownership/policy/mailbox, two bindings, transfer, CLI | M1-01→M1-06を契約先行固定して依存実装を開始。M1-13統合、M1-14価値実証・Sign-off |
| M2 | SSH/user-space/attach/outbox/ACK/two-hop/grants/Git/transfer/recovery/Windows | 異Targetの成果物を伴う実協調、断線復旧、多重Marker、三OSの実測 |
| M3 | traceability/evaluation/long-run/native regression/security/package/docs/RC | 同一候補SHAのT0〜T5/AC-01〜15、M3-07 Sign-off、release→mainは別途明示承認 |

通常ticketは局所T0〜T3、必要なProbeのみ実機、重いT4/T5・配布はマイルストーン/RCに集約。計画の作業単位・依存・受入はGitHub Issuesがdurable SoT。traceability.yamlで契約と証跡を追う。公開日・実装完了・実測PASSは未確定。

## GitHub work units

実装・実証の具体的な受入条件は各Issueが所有する。設計と重複する独立仕様は作らない。

| Phase | Issues | 先行条件・Gate |
|---|---|---|
| M0-02 | [#1](https://github.com/rebuildup/mace/issues/1), [PR #2](https://github.com/rebuildup/mace/pull/2) | 正本と計画の統合 |
| M0 | [#3–#8](https://github.com/rebuildup/mace/issues?q=is%3Aissue+M0-), [#44](https://github.com/rebuildup/mace/issues/44) | fixture #3 → probes #4–#6 → Advisory #7 → Gate #8; #44で初期機械検証 |
| M1 | [#9–#22](https://github.com/rebuildup/mace/issues?q=is%3Aissue+M1-) | #8 → #9 Domain → #10 Wire → 依存実装 → #21統合 → #22比較ゲート |
| M2 | [#23–#34](https://github.com/rebuildup/mace/issues?q=is%3Aissue+M2-) | #22 → SSH/Host/Outbox/Grant/Git/Transfer → #34実証 |
| M3 | [#35–#42](https://github.com/rebuildup/mace/issues?q=is%3Aissue+M3-) | #34 → 評価・検証・配布・文書 → #42 RC freeze |
| Operations | [#43](https://github.com/rebuildup/mace/issues/43) | main保護・merge method・native dependency metadata・Linearのreconcile |
| v0.0.1 | [#68–#75](https://github.com/rebuildup/mace/issues?q=is%3Aissue+v0.0.1-) | `release-0-0-1`（ADR-0007）。#68 workspace/配布基盤 → #69/#70 Core・wire 契約 → #71 runtime → #72 binding/#73 CLI → #74 協調ループ実証 → #75 RC/release PR。M0 sign-off に非依存 |

M0-02b (#44) は最終レビューの機械検証要件を早期に実装するための追加単位。M3-01 (#35) は初期validatorの資格確認モードと証跡収束を扱う。OPS-01 (#43) は製品機能ではなく運用基盤の残件。#8は両Issueに依存する。ネイティブIssue dependency metadataは接続制約で未設定。Issue本文のblocked-byチェックリストとtraceabilityを暫定的に整合させ、#43で正規化する。

## 依存・要求の初期検査

- GitHub readback: 43 Issues（M0-02 1、M0 probes 6、M1 14、M2 12、M3 8、運用/初期validator 2）。
- 103設計・検証ID（FR15/NFR8/INV15/F27/AC15/A14/EG9）を全て直接担当Issueへ割り当てた。全体ゲートだけに依存したIDなし。
- Issue間の依存リンク122本、循環なし、参照先欠落なし。
- この検査は計画の整合確認のみ。実装・実機・製品品質はNOT RUN。GitHub native dependency metadata、管理設定、CI内validatorは未反映。
