# ADR-0001: aude-skills framework の採用と project-local Skill 構成

- Status: Accepted
- Date: 2026-11-29
- Context: M0-01 プロジェクト初期化

## Context

Mace の開発環境を `rebuildup/aude-skills` の初期化・設計・開発・リリース運用方針に従って構築する。

## Decision

- 採用版: `rebuildup/aude-skills` **v0.14.2**（tag）、commit `bb2e80b90256015dd021cd2abb4f6a6b90415760`（2026-11-29 リリース、最新正式リリース）。v0.14.1（`2ac7951c01cdce3a59dade7eb6434e9b13382cb8`）からの更新は 2026-11-30 に実施。差分は github-delivery / skill-selection の文言修正と `resource-efficiency` の新規追加のみで、既存 routing 契約への影響なし。
- 適用 profile: `release-driven-solo`（default）。
- project-local Agent Skills は `.agents/skills/` に `--copy` で導入し、`skills-lock.json` を commit する。

### 導入した Skill と固定 revision

| Skill | source | ref / commit |
| --- | --- | --- |
| code-naming, system-quality, engineering-decisions, interaction-discipline, onboarding, agent-recovery, github-delivery, agent-delivery-estimation, design-refinement, quality-gate, correctness-assurance, security-maintenance, parallel-orchestration, sandbox-runtime, worktree-workflow, linear-release-control, skill-selection, resource-efficiency | rebuildup/aude-skills | `v0.14.2` / `bb2e80b90256015dd021cd2abb4f6a6b90415760` |
| writing-discipline, natural-japanese | rebuildup/writing-skills | commit `15b4c08344be401ef06472fea839079db13c0586`（tag なし・main HEAD） |
| code-review, diagnosing-bugs | mattpocock/skills | commit `bbadaa631c37af594e5a05c9cefacd9956136b18` |
| tdd（manual 起動） | cursor/plugins `pstack/skills/tdd` | commit `b7b93c36be9bcc36a74db438e0fd385d660bc559` |

`skills-lock.json`（version 2）が各 Skill の `computedHash` と install 先を記録する。

## 能力判定の要点（`catalog/capabilities.tsv` 準拠）

- always 系: engineering-decisions / interaction-discipline / onboarding / agent-recovery / skill-selection / system-quality(+code-naming) / prose-artifact(writing-discipline) / prose-japanese(natural-japanese) を導入。
- delivery: GitHub Issues/PR 運用のため github-delivery。release planning は profile 既定の Linear を想定し linear-release-control を導入（Linear workspace の実在は未確認、未使用なら縮小を検討）。
- quality: Rust コードベースのため quality-gate / correctness-assurance / security-maintenance / agent-delivery-estimation(M0-M3計画) を導入。
- design: 非自明な設計文書があるため design-refinement を導入。
- orchestration: 複数 worker 運用の既定に備え parallel-orchestration / sandbox-runtime / worktree-workflow を導入。実運用開始時に `templates/agent-routing/` と `.config/wt.toml` 等を materialize する。
- debugging: diagnosing-bugs。tdd は manual invocation のため root contract から path 指定で routing。
- resource: v0.14.2 で追加された resource-efficiency を導入。ディスク・キャッシュ・worktree 滞留などのリソース制約への対応判断（削除前の保護対象特定・可逆操作優先）を扱う。worktree 操作の正本は worktree-workflow、検証十分性は quality-gate に残る。

## 見送った候補

- `secrets-management`: application が secret を使う段階で導入（Infisical は profile 既定の SoT）。
- `security-audit`: 能動探索を選択した時のみ。
- `herdr-runtime` / `supervisor-boundary` / `orca-frontend`: Herdr / 専用 Supervisor / Orca を使う場合のみ。
- Web / 2D visual 系（web-platform, modern-web-guidance, design-discipline 等）: 対象に該当する実装が現れた時点で `skill-selection` により再判定。
- `policy-evaluation`: Skill/policy 変更時に都度導入を検討。

## Consequences

- Skill file と `skills-lock.json` を commit し、fresh clone で `bunx skills experimental_install` により復元可能。
- 外部 Skill の更新は `bunx skills update` + diff 確認の PR フローに従う。
- writing-skills / mattpocock / cursor には tag がないため commit SHA で固定。tag が発行されたら ref を tag へ移行する。
