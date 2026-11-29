# ADR-0004: GitHub 運用 baseline の適用と Issue 依存 metadata

Status: Accepted  
Date: 2026-11-29  
Related: ADR-0001, ADR-0003; OPS-01 / #43; github-delivery Skill baseline。

`github-delivery` Skill（aude-skills v0.14.1 固定）の baseline を `rebuildup/mace` の実リモートへ適用した記録。設定は API で変更し、readback で確認した。

## 適用内容と readback

### `main` branch protection

- required pull request reviews: 有効、`required_approving_review_count: 0`（個人開発で自己 approval を要求しない）
- `required_conversation_resolution: true`
- required status checks: なし（存在しない check 名を固定しない baseline に従う）
- `enforce_admins: true`（admin の日常 bypass を許可しない）
- `allow_force_pushes: false` / `allow_deletions: false`
- `restrictions: null`（push 制限ではなく PR 必須で担保）

readback（`GET /repos/rebuildup/mace/branches/main/protection`）で上記を確認済み。

### merge method

`PATCH /repos/rebuildup/mace`: `allow_merge_commit=true`、`allow_squash_merge=false`、`allow_rebase_merge=false`。merge commit のみ有効。readback 済み。

### release-only main の強制境界

GitHub 標準保護では PR head branch pattern を直接制約できない。`base == main` かつ `head == current release-*` の検証は merge executor（Agent/Coordinator）の preflight 責務とし、ruleset enforced と merge-executor policy enforced を区別して報告する（Skill baseline と同じ扱い）。

### Issue 依存 metadata

`docs/delivery/traceability.yaml` の `work_units[].depends_on`（Issue 番号）を canonical とし、`POST /repos/{owner}/{repo}/issues/{issue}/dependencies/blocked_by`（`issue_id` は整数の database id）で全エッジを登録した。`depends_on_work_units` のみを持ち Issue を持たない依存（M0-01 由来）は GitHub metadata の対象外であり、traceability.yaml が SoT として保持する。

readback: `#8` の blocked_by は `4 5 6 7 43 44`、`#34` は `31 32 33`、`#42` は `35 36 37 38 39 40 41` 等、traceability.yaml と一致することを確認した。#3←#1 は適用時に既登録であり重複追加は API が拒否した（冪等性はないため再実行時は "already been taken" を既登録として扱う）。

## Linear release planning

Linear connector / remote MCP は本環境に存在せず、Project の実在・権限を確認できなかった。`linear-release-control` の failure fallback に従い、implementation / release integration は停止せず、Linear Project state は未 materialize のまま GitHub evidence を canonical として保持する。Linear が利用可能になった時点で release goal / health を reconcile する。全 Issue の Linear mirror は行わない（profile 通り）。

## 残存制約

- GitHub rulesets（org/repo ruleset API）による head branch 制約は未導入。必要になれば別途検討する。
- `required_approving_review_count: 0` は GitHub API が受理した値であり、PR 必須・conversation resolution・enforce_admins の組合せで baseline を満たす。
