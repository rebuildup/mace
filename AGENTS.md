# Mace — Agent Root Contract

このファイルは agent 向けの dispatcher である。詳細 rule の正本は `.agents/skills/` の project-local Skill にあり、必要な場面でのみ読む。framework は `rebuildup/aude-skills` v0.15.3（commit `43d6393ba5bc2fe62df3123ccea9492ce51c4b04`）の release-driven solo profile に従う（`docs/adr/ADR-0001`）。

## Project

- Mace (`mace`): Rust 製ツール。対象環境は Linux / macOS / Windows。基盤 v0.0.x を先行公開し、製品成立は v0.1.0。
- プロダクト要求の正本は `docs/concept/CONCEPT-v1.0.md`、技術設計の正本は `docs/design/TECHNICAL-DESIGN-v1.0.md`。Concept v1.0は凍結、Technical Design v1.0 Finalが唯一の技術正本。M0 Evidence Gate と独立して進められる基盤実装・成立性実証の範囲は `docs/plan/DEVELOPMENT-PLAN.md` の現行ゴールに従う。正式 Binding の成立判定は既存 Gate を維持する。
- 文書の正本配置と版管理は `docs/README.md` と `docs/adr/ADR-0002` に従う。

## ゴール駆動の進行

着手・再開時に `docs/plan/DEVELOPMENT-PLAN.md` の現行ゴール、現行 release head、関連 Issue/PR と証跡を照合する。ゴール達成に必要な作業を自律選択し、実装・局所検証・統合・実利用・改善を反復する。個別作業完了や中間報告では停止しない。停止条件・権限境界は同計画および既存の release-driven profile に従う。

## Sources of truth

- released source state: `main`
- release integration line: `release-x-y-z`（基盤と製品の現行系統は開発計画を参照）
- durable work / acceptance criteria / dependency: GitHub Issues（title/body は日本語）
- review / validation evidence: GitHub Pull Requests
- secret value: Infisical（application が secret を使う段階で `secrets-management` に従い導入。plaintext `.env` を canonical store にしない）

## Bootstrap / validation

- toolchain: `rust-toolchain.toml`（rustup shim が canonical。mise.toml に rust version の独立 pin を作らない）
- `mise run setup` — 依存取得 + build
- `mise run test` / `mise run lint` / `mise run build`
- 品質ゲートの stage 別定義は `quality/profile.yaml` が正本

## 作業開始の約束

GitHub Issue 番号のみの branch → 最初の meaningful commit → 直ちに push → 直ちに PR（active なら Draft、readiness を満たせば Ready）。ticket-class PR は自律 landing、`release-* -> main` は explicit user authorization が必要。詳細は `.agents/skills/github-delivery/SKILL.md`。

## Skill routing（能力 → 担当）

| 能力 | Skill（`.agents/skills/` 配下） | 使う場面 |
| --- | --- | --- |
| 実装判断の優先順位・user へ返す判断 | engineering-decisions | 設計・実装・修正方針の決定時 |
| 全体品質・要求保存・アンチケース | system-quality | 初期化・新規実装・機能追加・要求変更・再構成時 |
| 命名・責務・階層 | code-naming | コードの初回実装・追加・変更・リネーム時 |
| 品質ゲート・検証レベル | quality-gate | 検証設計・CI・動作確認レベルの判断時 |
| 不変条件の保証設計 | correctness-assurance | 重要な不変条件を持つ処理の設計時 |
| GitHub delivery | github-delivery | Issue/branch/PR/release の運用時 |
| release planning | linear-release-control | Linear で release goal/health を管理する場合 |
| 見積もり | agent-delivery-estimation | 中長期の release 計画・capacity 判断時 |
| 脆弱性情報 | security-maintenance | dependency / framework の脆弱性対応時 |
| 設計前整理 | design-refinement | 非自明な feature/architecture/product design の実装前 |
| prose（文書・Issue・PR） | writing-discipline | README/ADR/Issue/PR/commit 等の文章を書く時 |
| 日本語の自然さ | natural-japanese | 日本語の読み手向け文章の推敲時 |
| 中断復旧 | agent-recovery | session/sandbox 中断からの復旧時 |
| onboarding docs | onboarding | fresh contributor 向け docs の整備・更新時 |
| 並行委譲 | parallel-orchestration | subagent / 複数 worker への分解・委譲時 |
| worker runtime 分離 | sandbox-runtime | implementation worker の独立 runtime が必要な時 |
| worktree lifecycle | worktree-workflow | worktree 作成・削除・cache 運用時 |
| リソース効率（ディスク・キャッシュ・長時間ジョブ） | resource-efficiency | 容量逼迫・不要生成物・重複検証の削減判断時 |
| Skill 選定 | skill-selection | 新しい Skill 導入・再評価時 |
| バグ診断 | diagnosing-bugs | 再現できる失敗・性能劣化の診断時 |
| diff レビュー | code-review | branch/PR の規約・仕様照合レビュー時 |
| TDD（**手動起動**） | `.agents/skills/tdd/SKILL.md` | user が明示的に TDD/失敗 test を求めた時、または安価な回帰 test 経路が明確な bug 修正時 |

## House rules

- source code（identifier・comment・developer log を含む）と commit message は英語。internal documentation・Issue・PR・review discussion は日本語。localization resource は例外。
- commit message 形式: `<work-prefix>: <ごく短い title>`
- text search は `rg` / `rg --files`
- 新しい script を `.py` で追加しない。project の言語（Rust）か shell を使う
- 新しい container definition は `Containerfile`
- project 固有の rule を global 設定・home directory・agent の私的 memory にだけ置かない。repository に残す

## 文書を書く前に

残る文章（README・ADR・Issue・PR・commit・設計文書）を書く前に `writing-discipline`（日本語なら `natural-japanese` も）を読む。

## Deferred（現時点で未 materialize）

- `templates/agent-routing/` の route 契約: top-level 委譲を実際に行う段階で導入
- worktree の setup/teardown 入口（`.config/wt.toml`・`scripts/worktree/`・`orca.yaml`）: worktree 運用開始時に `worktree-workflow` に従い materialize
- GitHub remote: `rebuildup/mace`、初期 main は d3bf32e。main 保護・merge method・native Issue dependency metadata・Linear確認は OPS-01 (#43) で reconcile。管理設定を適用済みと見なさない。

## Mace 固有の開発ゲート

- 正本は `docs/README.md` の参照に従う。各IssueからFR/NFR/INV/F/AC、契約、テストID、証跡へ追跡する。`docs/delivery/traceability.yaml` を更新し、未実施をPASSにしない。
- M0-07、M1-14、M3-07の明示的な人間Sign-offはマイルストーンの成立判定のみ。通常ticket PRは採用済みquality gate後に自律landingする。release PRの承認は別。
- #8（M0-07）は能力成立・正式サポート認定の境界であり、M1-08/M1-09 の候補Binding実装は実装依存成立後に #8 sign-off を待たず進める。正式認定と Evidence Gate 判定の条件は維持し、未成立能力をPASSにしない（ADR-0011）。
- M1-01 Domain＋境界Trait → M1-06 wire型を固定し、その後に依存実装を並列化する。
- A-02は専用CLI/MCPをシステムプロンプトで誘導しただけ、非公開内部ファイルの改変、文字列横取り・擬似状態でPASSとしない。必要な正式境界を実測する。
- 正本の受入条件・Conceptを局所実装の都合で縮小しない。未確定はEvidence Gateとして明示する。
